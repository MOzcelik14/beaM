//! Integration bridge connecting `beaM` to **prisM. Engine** (`media-video`)
//! for multithreaded pooled RGBA8 scaling and zero-copy GPU upload descriptors.

use std::sync::OnceLock;

use media_core::{FrameInfo, TimeBase};
use media_video::{
    scale_video_frame_pooled, FramePool, PixelFormat, Plane, ScaleAlgorithm, VideoFrame,
    VideoFramePool,
};

fn shared_pool() -> &'static VideoFramePool {
    static POOL: OnceLock<VideoFramePool> = OnceLock::new();
    POOL.get_or_init(|| VideoFramePool::new(8, 128 * 1024 * 1024))
}

/// Resizes an `Rgba8` pixel buffer `(src_w x src_h)` to `(dst_w x dst_h)` using
/// **prisM. Engine**'s multithreaded pooled scaler (`Nearest` / `Bilinear` / `Bicubic`).
pub fn resize_rgba8_prism(
    rgba: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    algorithm: ScaleAlgorithm,
) -> Result<Vec<u8>, String> {
    let row_bytes = (src_w as usize)
        .checked_mul(4)
        .ok_or_else(|| "source row_bytes overflow".to_owned())?;
    let expected = row_bytes
        .checked_mul(src_h as usize)
        .ok_or_else(|| "source buffer size overflow".to_owned())?;
    if rgba.len() < expected {
        return Err(format!(
            "RGBA buffer too small: expected {expected}, got {}",
            rgba.len()
        ));
    }

    let pool = shared_pool();
    let mut src_frame = pool
        .acquire(
            src_w,
            src_h,
            PixelFormat::Rgba8,
            FrameInfo::new(TimeBase::MICROSECONDS),
        )
        .map_err(|e| e.to_string())?;
    if let Some(plane) = src_frame.buffer.planes_mut().get_mut(0) {
        plane.data_mut()[..expected].copy_from_slice(&rgba[..expected]);
    }

    let scaled = scale_video_frame_pooled(&src_frame, dst_w, dst_h, algorithm, pool);
    pool.release(src_frame);
    let scaled_frame = scaled.map_err(|e| e.to_string())?;

    let out = scaled_frame
        .buffer
        .plane(0)
        .map(|p| p.data().to_vec())
        .ok_or_else(|| "missing scaled RGBA plane".to_owned())?;
    pool.release(scaled_frame);
    Ok(out)
}

/// Wraps an owned `Rgba8` buffer in a **prisM. Engine** [`VideoFrame`] so callers
/// can obtain a zero-copy [`media_video::FrameUploadView`] via `.as_upload_view()`.
pub fn wrap_rgba8_frame(rgba: Vec<u8>, width: u32, height: u32) -> Result<VideoFrame, String> {
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or_else(|| "row_bytes overflow".to_owned())?;
    let plane =
        Plane::new(rgba, row_bytes, row_bytes, height as usize).map_err(|e| e.to_string())?;
    Ok(VideoFrame {
        info: FrameInfo::new(TimeBase::MICROSECONDS),
        width,
        height,
        format: PixelFormat::Rgba8,
        color_space: media_video::ColorSpace::Srgb,
        color_range: media_video::ColorRange::Full,
        buffer: media_video::PixelBuffer::from_planes(vec![plane]),
    })
}

#[cfg(test)]
mod tests {
    use media_video::ScaleAlgorithm;

    use super::{resize_rgba8_prism, wrap_rgba8_frame};

    #[test]
    fn prism_video_resizes_rgba8_and_exposes_zero_copy_upload_view() {
        let src = vec![200_u8; 32 * 32 * 4];
        let resized =
            resize_rgba8_prism(&src, 32, 32, 16, 16, ScaleAlgorithm::Bicubic).expect("resize");
        assert_eq!(resized.len(), 16 * 16 * 4);
        assert_eq!(resized[0], 200);

        let frame = wrap_rgba8_frame(resized, 16, 16).expect("wrap");
        let view = frame.as_upload_view();
        assert_eq!(view.width, 16);
        assert_eq!(view.height, 16);
        assert_eq!(view.planes.len(), 1);
        assert!(view.planes[0].is_tightly_packed());
    }
}
