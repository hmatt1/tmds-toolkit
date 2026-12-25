//! What goes wrong on a device beside the renderer's own calls.

/// Device-wide GPU failures, recorded instead of panicking: errors no error scope caught (wgpu's
/// default handler panics on native) and the loss of the device. Install once per device
/// ([`GpuHealth::install`]); the app shows what it records.
#[derive(Clone, Default)]
pub struct GpuHealth {
    inner: std::sync::Arc<std::sync::Mutex<HealthState>>,
    /// Called after something is recorded (an app requests a repaint, so the failure shows even when
    /// nothing else redraws; on the web these callbacks arrive asynchronously).
    wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
}

impl std::fmt::Debug for GpuHealth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuHealth")
            .field("inner", &self.inner)
            .field("wake", &self.wake.is_some())
            .finish()
    }
}

#[derive(Debug, Default)]
struct HealthState {
    lost: Option<String>,
    errors: Vec<String>,
    suppressed: usize,
}

/// Uncaptured errors kept until read ([`GpuHealth::take_errors`]); later ones are only counted.
pub const MAX_KEPT_GPU_ERRORS: usize = 16;

impl GpuHealth {
    /// Installs the uncaptured-error handler and the device-lost callback on `device` (replacing
    /// any installed before). Install it before creating anything on the device, so no error can
    /// reach wgpu's default (panicking) handler first.
    pub fn install(device: &wgpu::Device) -> Self {
        Self::install_waking(device, None)
    }

    /// For tests: as if the device were lost now, without taking it from whoever shares it.
    pub fn simulate_loss(&self) {
        self.with(|s| s.lost = Some("simulated".into()));
        self.wake();
    }

    /// [`GpuHealth::install`], and `wake` is called after every recorded error or device loss. It runs
    /// inside wgpu's callback: keep it short and non-blocking (requesting a repaint is right), and it
    /// must not panic.
    pub fn install_waking(
        device: &wgpu::Device,
        wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let health = Self {
            wake,
            ..Self::default()
        };
        let h = health.clone();
        device.on_uncaptured_error(std::sync::Arc::new(move |e: wgpu::Error| {
            h.record_error(e.to_string());
            h.wake();
        }));
        let h = health.clone();
        device.set_device_lost_callback(move |reason, message| {
            // `Destroyed` is an explicit `Device::destroy`, not a failure.
            if reason != wgpu::DeviceLostReason::Destroyed {
                h.with(|s| s.lost = Some(format!("{reason:?}: {message}")));
                h.wake();
            }
        });
        health
    }

    fn wake(&self) {
        if let Some(w) = &self.wake {
            w();
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut HealthState) -> R) -> R {
        let mut s = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut s)
    }

    fn record_error(&self, e: String) {
        self.with(|s| {
            if s.errors.len() < MAX_KEPT_GPU_ERRORS {
                s.errors.push(e);
            } else {
                s.suppressed += 1;
            }
        });
    }

    /// Why the device was lost, if it was. Nothing can be drawn on it afterwards.
    #[must_use]
    pub fn device_lost(&self) -> Option<String> {
        self.with(|s| s.lost.clone())
    }

    /// Records the loss of the device as the callback would, for code that learns of it another way (and tests, which
    /// cannot lose a device they share).
    pub fn mark_lost(&self, reason: &str) {
        self.with(|s| s.lost = Some(reason.to_owned()));
        self.wake();
    }

    /// The uncaptured errors recorded since the last call, and how many more were dropped.
    #[must_use]
    pub fn take_errors(&self) -> (Vec<String>, usize) {
        self.with(|s| {
            (
                std::mem::take(&mut s.errors),
                std::mem::take(&mut s.suppressed),
            )
        })
    }
}
