use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub(super) struct Clock {
    #[cfg(not(target_arch = "wasm32"))]
    start: tokio::time::Instant,
}

impl Clock {
    pub(super) fn start() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            start: tokio::time::Instant::now(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn now(&self) -> f64 {
        super::remote::web::elapsed().as_secs_f64() * 1000.0
    }

    pub(super) async fn until(&self, at: f64) {
        let left = (at - self.now()).max(1.0);
        super::remote::delay(Duration::from_secs_f64(left / 1000.0)).await;
    }
}
