//! Limite global de velocidade (balde de fichas compartilhado por todas as
//! conexões de todos os downloads).

use std::sync::Mutex;
use std::time::Duration;
use tokio::time::Instant;

pub struct RateLimiter {
    inner: Mutex<Inner>,
}

struct Inner {
    /// Bytes por segundo; 0 = sem limite.
    rate: u64,
    /// Fichas disponíveis (pode ficar negativo = "dívida" a pagar dormindo).
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    pub fn new(bytes_per_sec: u64) -> Self {
        Self {
            inner: Mutex::new(Inner {
                rate: bytes_per_sec,
                tokens: bytes_per_sec as f64,
                last: Instant::now(),
            }),
        }
    }

    pub fn rate(&self) -> u64 {
        self.lock().rate
    }

    pub fn set_rate(&self, bytes_per_sec: u64) {
        let mut s = self.lock();
        s.rate = bytes_per_sec;
        s.tokens = s.tokens.min(bytes_per_sec as f64);
        s.last = Instant::now();
    }

    /// Reserva `n` bytes, dormindo o necessário para respeitar o limite.
    pub async fn acquire(&self, n: usize) {
        let wait = {
            let mut s = self.lock();
            if s.rate == 0 {
                return;
            }
            let now = Instant::now();
            let elapsed = now.duration_since(s.last).as_secs_f64();
            s.last = now;
            let cap = s.rate as f64; // rajada máxima de 1 s
            s.tokens = (s.tokens + elapsed * s.rate as f64).min(cap);
            s.tokens -= n as f64;
            if s.tokens >= 0.0 {
                return;
            }
            Duration::from_secs_f64(-s.tokens / s.rate as f64)
        };
        tokio::time::sleep(wait).await;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn unlimited_does_not_wait() {
        let rl = RateLimiter::new(0);
        let t0 = Instant::now();
        rl.acquire(10_000_000).await;
        assert_eq!(t0.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn enforces_rate() {
        let rl = RateLimiter::new(1000);
        let t0 = Instant::now();
        // 1000 de rajada + 3000 a pagar = ~3 s
        for _ in 0..40 {
            rl.acquire(100).await;
        }
        let secs = t0.elapsed().as_secs_f64();
        assert!((2.9..=3.2).contains(&secs), "levou {secs}s");
    }

    #[tokio::test(start_paused = true)]
    async fn change_rate_at_runtime() {
        let rl = RateLimiter::new(100);
        rl.set_rate(0);
        let t0 = Instant::now();
        rl.acquire(1_000_000).await;
        assert_eq!(t0.elapsed(), Duration::ZERO);
        assert_eq!(rl.rate(), 0);
    }
}
