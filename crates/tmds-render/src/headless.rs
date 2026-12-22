//! Headless rendering: creates its own device, draws one frame, reads it back.

use crate::RenderError;
use crate::gpu::{Renderer, RgbaImage};
use crate::model::RenderModel;
use crate::scene::Scene;

/// A device without a window, with the instance and adapter it came from (egui-wgpu's `RenderState` wants them).
pub struct HeadlessGpu {
    /// The instance.
    pub instance: wgpu::Instance,
    /// The adapter.
    pub adapter: wgpu::Adapter,
    /// The device.
    pub device: wgpu::Device,
    /// Its queue.
    pub queue: wgpu::Queue,
}

/// Creates a wgpu device without a window: native backends (honouring `WGPU_BACKEND` and friends),
/// WebGPU in the browser.
///
/// # Errors
/// [`RenderError::NoAdapter`] when no adapter is found, [`RenderError::Device`] when the device
/// cannot be created.
pub async fn create_gpu() -> Result<HeadlessGpu, RenderError> {
    #[cfg(target_arch = "wasm32")]
    let desc = {
        let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
        d.backends = wgpu::Backends::BROWSER_WEBGPU;
        d
    };
    #[cfg(not(target_arch = "wasm32"))]
    let desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    let instance = wgpu::Instance::new(desc);
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions::default())
        .await
        .map_err(|e| RenderError::NoAdapter(e.to_string()))?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("tmds-render headless device"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        })
        .await
        .map_err(|e| RenderError::Device(e.to_string()))?;
    Ok(HeadlessGpu {
        instance,
        adapter,
        device,
        queue,
    })
}

/// [`create_gpu`], returning the device, its queue and the adapter description.
///
/// # Errors
/// As [`create_gpu`].
pub async fn create_device() -> Result<(wgpu::Device, wgpu::Queue, wgpu::AdapterInfo), RenderError>
{
    let gpu = create_gpu().await?;
    Ok((gpu.device, gpu.queue, gpu.adapter.get_info()))
}

/// Renders one frame of `model` with `scene` at `width` × `height` and returns the pixels.
///
/// # Errors
/// Any [`RenderError`]: no adapter, invalid model, bad size, readback failure.
pub async fn render_to_rgba(
    width: u32,
    height: u32,
    model: &RenderModel,
    scene: &Scene,
) -> Result<RgbaImage, RenderError> {
    let (device, queue, _) = create_device().await?;
    let mut renderer = Renderer::new(&device, &queue);
    let gpu = renderer.upload(model)?;
    let target = renderer.create_target(width, height)?;
    renderer.render(&target, &gpu, scene)?;
    // Awaited, not polled: on the web the error scopes resolve only after control returns to the browser.
    if let Some(e) = renderer.flush_errors().await {
        return Err(RenderError::Readback(format!(
            "GPU error during the frame: {e}"
        )));
    }
    renderer.read_rgba(&target).await
}

/// [`render_to_rgba`], blocking (native only).
///
/// # Errors
/// As [`render_to_rgba`].
#[cfg(not(target_arch = "wasm32"))]
pub fn render_to_rgba_blocking(
    width: u32,
    height: u32,
    model: &RenderModel,
    scene: &Scene,
) -> Result<RgbaImage, RenderError> {
    pollster::block_on(render_to_rgba(width, height, model, scene))
}
