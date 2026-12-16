use super::*;

impl BeamApp {
    pub(super) fn upload_proxy_and_render(
        &mut self,
        frame: &mut eframe::Frame,
        decoded: DecodedImage,
    ) {
        let Some(render_state) = frame.wgpu_render_state() else {
            self.error_message = Some("GPU RenderState not available".to_string());
            return;
        };

        let device = &render_state.device;
        let queue = &render_state.queue;

        if self.edit_pipeline.is_none() {
            match EditPipeline::new_for_adapter(
                device,
                &render_state.adapter,
                wgpu::TextureFormat::Rgba8Unorm,
            ) {
                Ok(p) => self.edit_pipeline = Some(p),
                Err(e) => {
                    log::error!("Failed to initialize GPU EditPipeline: {e}");
                    self.error_message =
                        Some(t!("gpu_init_error", "error" => e.to_string()).to_string());
                    return;
                }
            }
        }
        let Some(pipeline) = self.edit_pipeline.as_mut() else {
            return;
        };

        // Upload proxy image in linear Rec.2020
        let gpu_proxy = match GpuImage::from_rgba32f(
            device,
            queue,
            decoded.proxy_width,
            decoded.proxy_height,
            &decoded.proxy_data,
        ) {
            Ok(img) => img,
            Err(e) => {
                self.error_message = Some(format!("Failed to upload proxy to GPU: {e}"));
                return;
            }
        };

        // Create the display target texture (Rgba8Unorm)
        let display_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("beam_display_target_texture"),
            size: wgpu::Extent3d {
                width: decoded.proxy_width,
                height: decoded.proxy_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        let display_view = display_texture.create_view(&wgpu::TextureViewDescriptor::default());

        // Run edit pipeline with active proofing/clipping/peaking options
        pipeline.render_with_proof_options(
            device,
            queue,
            &gpu_proxy,
            &display_view,
            &self.edit_stack,
            self.crop_mode_active,
            self.show_shadow_clipping,
            self.show_highlight_clipping,
            self.soft_proof_space,
            self.show_gamut_warning,
            self.show_focus_peaking,
        );

        // Create and render Before (unedited baseline) texture
        let before_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("beam_before_target_texture"),
            size: wgpu::Extent3d {
                width: decoded.proxy_width,
                height: decoded.proxy_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let before_view = before_texture.create_view(&wgpu::TextureViewDescriptor::default());
        pipeline.render(
            device,
            queue,
            &gpu_proxy,
            &before_view,
            &EditStack::default(),
        );

        // Register or update egui native textures
        let mut renderer = render_state.renderer.write();
        if let Some(old_full_id) = self.egui_full_texture_id.take() {
            renderer.free_texture(&old_full_id);
        }
        if let Some(existing_id) = self.egui_texture_id {
            renderer.update_egui_texture_from_wgpu_texture(
                device,
                &display_view,
                wgpu::FilterMode::Linear,
                existing_id,
            );
        } else {
            let id =
                renderer.register_native_texture(device, &display_view, wgpu::FilterMode::Linear);
            self.egui_texture_id = Some(id);
        }

        if let Some(existing_before_id) = self.egui_before_texture_id {
            renderer.update_egui_texture_from_wgpu_texture(
                device,
                &before_view,
                wgpu::FilterMode::Linear,
                existing_before_id,
            );
        } else {
            let id =
                renderer.register_native_texture(device, &before_view, wgpu::FilterMode::Linear);
            self.egui_before_texture_id = Some(id);
        }
        drop(renderer);

        let pw = decoded.proxy_width as usize;
        let ph = decoded.proxy_height as usize;
        self.histogram_data = if pw > 0 && ph > 0 && decoded.proxy_data.len() >= pw * ph * 4 {
            let step = (pw.max(ph) / 160).max(1);
            let sw = pw.div_ceil(step) as u32;
            let sh = ph.div_ceil(step) as u32;
            let mut sample = Vec::with_capacity((sw * sh * 4) as usize);
            for y in (0..ph).step_by(step) {
                for x in (0..pw).step_by(step) {
                    let idx = (y * pw + x) * 4;
                    sample.extend_from_slice(&decoded.proxy_data[idx..idx + 4]);
                }
            }
            let edited = beam_media::decoder::apply_cpu_edits(sw, sh, &sample, &self.edit_stack);
            Some(HistogramData::compute_from_rgba32f_dims(
                &edited,
                sw as usize,
                sh as usize,
            ))
        } else {
            None
        };
        self.texture_aspect_ratio =
            calculate_effective_aspect_ratio(decoded.width, decoded.height, &self.edit_stack.crop);
        self.gpu_display_texture = Some(display_texture);
        self.gpu_before_texture = Some(before_texture);
        self.gpu_proxy_image = Some(gpu_proxy);
        self.current_image = Some(Box::new(decoded));
        self.gpu_full_image = None;
        self.gpu_full_texture = None;
        self.zoom_level = 1.0;
        self.pan_offset = Vec2::ZERO;
        self.is_one_to_one = false;

        // Automatically register photo in library database
        if let Some(path) = &self.current_path {
            if let Ok(record) = self.library_db.import_file(path, &self.thumbnail_cache_dir) {
                self.library_state.selected_photo_id = Some(record.id);
            }
            self.library_state.needs_refresh = true;
        }
    }

    /// Ensure full resolution texture is uploaded and rendered with current edit stack
    pub(super) fn ensure_full_res_rendered(&mut self, frame: &mut eframe::Frame) {
        let (Some(render_state), Some(pipeline), Some(decoded)) = (
            frame.wgpu_render_state(),
            &mut self.edit_pipeline,
            &self.current_image,
        ) else {
            return;
        };

        let device = &render_state.device;
        let queue = &render_state.queue;

        if self.gpu_full_image.is_none() {
            let gpu_full = match GpuImage::from_rgba32f(
                device,
                queue,
                decoded.width,
                decoded.height,
                &decoded.data,
            ) {
                Ok(img) => img,
                Err(e) => {
                    log::warn!("Failed to upload full resolution image to GPU: {e}");
                    return;
                }
            };
            self.gpu_full_image = Some(gpu_full);
        }

        if self.gpu_full_texture.is_none() {
            let full_texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("beam_full_display_target_texture"),
                size: wgpu::Extent3d {
                    width: decoded.width,
                    height: decoded.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            self.gpu_full_texture = Some(full_texture);
        }

        let Some(gpu_full) = &self.gpu_full_image else {
            return;
        };
        let Some(full_texture) = &self.gpu_full_texture else {
            return;
        };
        let full_view = full_texture.create_view(&wgpu::TextureViewDescriptor::default());

        pipeline.render_with_proof_options(
            device,
            queue,
            gpu_full,
            &full_view,
            &self.edit_stack,
            self.crop_mode_active,
            self.show_shadow_clipping,
            self.show_highlight_clipping,
            self.soft_proof_space,
            self.show_gamut_warning,
            self.show_focus_peaking,
        );

        let mut renderer = render_state.renderer.write();
        if let Some(existing_id) = self.egui_full_texture_id {
            renderer.update_egui_texture_from_wgpu_texture(
                device,
                &full_view,
                wgpu::FilterMode::Linear,
                existing_id,
            );
        } else {
            let id = renderer.register_native_texture(device, &full_view, wgpu::FilterMode::Linear);
            self.egui_full_texture_id = Some(id);
        }
    }

    /// Re-render the existing proxy with updated slider values (takes <1ms on GPU)
    pub(super) fn re_render_edits(&mut self, frame: &mut eframe::Frame) {
        let (Some(render_state), Some(gpu_proxy), Some(display_tex), Some(pipeline)) = (
            frame.wgpu_render_state(),
            &self.gpu_proxy_image,
            &self.gpu_display_texture,
            &mut self.edit_pipeline,
        ) else {
            return;
        };

        if let Some(img) = &self.current_image {
            if self.crop_mode_active {
                let (w, h) = if self.edit_stack.crop.rotation == 90
                    || self.edit_stack.crop.rotation == 270
                {
                    (img.height as f32, img.width as f32)
                } else {
                    (img.width as f32, img.height as f32)
                };
                self.texture_aspect_ratio = w / h;
            } else {
                self.texture_aspect_ratio =
                    calculate_effective_aspect_ratio(img.width, img.height, &self.edit_stack.crop);
            }
        }

        let device = &render_state.device;
        let queue = &render_state.queue;
        let display_view = display_tex.create_view(&wgpu::TextureViewDescriptor::default());

        pipeline.render_with_proof_options(
            device,
            queue,
            gpu_proxy,
            &display_view,
            &self.edit_stack,
            self.crop_mode_active,
            self.show_shadow_clipping,
            self.show_highlight_clipping,
            self.soft_proof_space,
            self.show_gamut_warning,
            self.show_focus_peaking,
        );

        if self.is_one_to_one {
            self.ensure_full_res_rendered(frame);
        }

        if let Some(img) = &self.current_image {
            let pw = img.proxy_width as usize;
            let ph = img.proxy_height as usize;
            if pw > 0 && ph > 0 && img.proxy_data.len() >= pw * ph * 4 {
                let step = (pw.max(ph) / 160).max(1);
                let sw = pw.div_ceil(step) as u32;
                let sh = ph.div_ceil(step) as u32;
                let mut sample = Vec::with_capacity((sw * sh * 4) as usize);
                for y in (0..ph).step_by(step) {
                    for x in (0..pw).step_by(step) {
                        let idx = (y * pw + x) * 4;
                        sample.extend_from_slice(&img.proxy_data[idx..idx + 4]);
                    }
                }
                let edited =
                    beam_media::decoder::apply_cpu_edits(sw, sh, &sample, &self.edit_stack);
                self.histogram_data = Some(HistogramData::compute_from_rgba32f_dims(
                    &edited,
                    sw as usize,
                    sh as usize,
                ));
            }
        }
    }
}
