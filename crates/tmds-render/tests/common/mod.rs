//! The GPU for tests: one device per test process, created once, never destroyed, used by one test at a time. Shared
//! by this crate's test binaries, its unit tests and (by path) tmds-app's.
//!
//! Tests used to create and drop a device each, in parallel. On Windows with NVIDIA's Vulkan driver (32.0.16.1088)
//! that deadlocks now and then (8 of 180 runs, on any of the test binaries): a driver thread that is exiting waits,
//! inside the driver's DLL detach and so under Windows' loader lock, for another driver thread to end, while
//! `vkCreateDevice` on a test's thread loads a DLL and needs the same lock. With one device that lives as long as the
//! process, no device is created while another's threads exit.

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use tmds_render::wgpu;
use tmds_render::{HeadlessGpu, RenderError};

/// The shared device, held by one test until dropped.
// Not every test binary uses every field.
#[allow(dead_code)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    _turn: MutexGuard<'static, ()>,
}

/// Whatever a test installed (`GpuHealth` replaces the handler), also when it fails: errors outside the renderer's
/// error scopes make the next test that causes them fail again. Runs before the turn is passed on.
impl Drop for Gpu {
    fn drop(&mut self) {
        panic_on_uncaptured_errors(&self.device);
    }
}

fn panic_on_uncaptured_errors(device: &wgpu::Device) {
    device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| {
        panic!("uncaptured GPU error: {e}")
    }));
}

/// The device, or `None` after a loud skip message when the machine has no GPU adapter. With `TMDS_REQUIRE_GPU=1` a
/// missing adapter fails the test instead.
pub fn gpu(test: &str) -> Option<Gpu> {
    static TURN: Mutex<()> = Mutex::new(());
    static GPU: OnceLock<Result<HeadlessGpu, String>> = OnceLock::new();
    // A failed test poisons the lock; the device itself is still good.
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let made = GPU.get_or_init(|| match pollster::block_on(tmds_render::create_gpu()) {
        Ok(g) => {
            panic_on_uncaptured_errors(&g.device);
            Ok(g)
        }
        Err(RenderError::NoAdapter(e)) => Err(e),
        Err(e) => panic!("{test}: device: {e}"),
    });
    match made {
        Ok(g) => {
            let info = g.adapter.get_info();
            eprintln!("{test}: rendering on {} ({:?})", info.name, info.backend);
            Some(Gpu {
                device: g.device.clone(),
                queue: g.queue.clone(),
                instance: g.instance.clone(),
                adapter: g.adapter.clone(),
                _turn: turn,
            })
        }
        Err(e) => {
            assert!(
                std::env::var("TMDS_REQUIRE_GPU").as_deref() != Ok("1"),
                "{test}: TMDS_REQUIRE_GPU=1 but there is no GPU adapter ({e})"
            );
            eprintln!("\n!!!!!!!!!! SKIPPED {test}: no GPU adapter ({e}) !!!!!!!!!!\n");
            None
        }
    }
}
