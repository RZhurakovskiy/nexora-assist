//! Interface counters are local. Only opt-in checks contact Cloudflare.
use eframe::egui::Context;
use std::{
    io::Read,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use sysinfo::Networks;

const INTERVAL: Duration = Duration::from_secs(1);
const COUNTRY_INTERVAL: Duration = Duration::from_secs(900);
const SIZE: u64 = 4 * 1024 * 1024;

#[derive(Default)]
pub struct Network {
    samples: Option<Receiver<(f64, f64)>>,
    pub rates: Option<(f64, f64)>,
    lookup: Option<Receiver<Option<String>>>,
    last_lookup: Option<Instant>,
    pub country: Option<String>,
    probe: Option<Receiver<Option<f64>>>,
    pub measured: Option<Result<f64, ()>>,
}
fn mbps(bytes: u64, period: Duration) -> f64 {
    bytes as f64 * 8. / period.as_secs_f64().max(0.001) / 1_000_000.
}
pub fn rate(speed: f64) -> String {
    if speed > 0. && speed < 0.01 {
        "<0,01".into()
    } else if speed >= 100. {
        format!("{speed:.0}")
    } else {
        format!("{speed:.2}").replace('.', ",")
    }
}
fn sample(ctx: Context) -> Receiver<(f64, f64)> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut networks = Networks::new_with_refreshed_list();
        let mut last = Instant::now();
        loop {
            thread::sleep(INTERVAL);
            networks.refresh(true);
            let now = Instant::now();
            let elapsed = now.duration_since(last);
            last = now;
            let (mut down, mut up) = (0_u64, 0_u64);
            for (name, data) in networks.list() {
                if name == "lo" || name.to_ascii_lowercase().contains("loopback") {
                    continue;
                }
                down = down.saturating_add(data.received());
                up = up.saturating_add(data.transmitted());
            }
            if tx.send((mbps(down, elapsed), mbps(up, elapsed))).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    rx
}
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .max_redirects(0)
        .build()
        .into()
}
fn country_code(trace: &str) -> Option<String> {
    let s = trace.lines().find_map(|s| s.strip_prefix("loc="))?;
    (s.len() == 2 && s != "XX" && s.bytes().all(|b| b.is_ascii_uppercase())).then(|| s.to_owned())
}
fn fetch_country() -> Option<String> {
    let mut res = agent()
        .get("https://speed.cloudflare.com/cdn-cgi/trace")
        .call()
        .ok()?;
    let mut text = String::new();
    res.body_mut()
        .as_reader()
        .take(4096)
        .read_to_string(&mut text)
        .ok()?;
    country_code(&text)
}
fn speed_test() -> Option<f64> {
    let mut res = agent()
        .get(format!("https://speed.cloudflare.com/__down?bytes={SIZE}"))
        .call()
        .ok()?;
    let start = Instant::now();
    let got = std::io::copy(
        &mut res.body_mut().as_reader().take(SIZE + 1),
        &mut std::io::sink(),
    )
    .ok()?;
    (got == SIZE).then(|| mbps(got, start.elapsed()))
}
fn spawn<T: Send + 'static>(ctx: &Context, job: fn() -> Option<T>) -> Receiver<Option<T>> {
    let ctx = ctx.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(job());
        ctx.request_repaint();
    });
    rx
}
fn receive<T>(slot: &mut Option<Receiver<Option<T>>>) -> Option<Option<T>> {
    let value = match slot.as_ref()?.try_recv() {
        Ok(v) => v,
        Err(TryRecvError::Disconnected) => None,
        Err(TryRecvError::Empty) => return None,
    };
    *slot = None;
    Some(value)
}
impl Network {
    pub fn tick(&mut self, ctx: &Context, enabled: bool) {
        let rx = self.samples.get_or_insert_with(|| sample(ctx.clone()));
        if let Ok(rates) = rx.try_recv() {
            self.rates = Some(rates);
        }
        if !enabled {
            self.lookup = None;
            self.country = None;
            self.last_lookup = None;
        } else {
            if let Some(result) = receive(&mut self.lookup) {
                self.country = result;
            }
            if self.lookup.is_none()
                && self
                    .last_lookup
                    .is_none_or(|t| t.elapsed() >= COUNTRY_INTERVAL)
            {
                self.refresh(ctx);
            }
        }
        if let Some(result) = receive(&mut self.probe) {
            self.measured = Some(result.ok_or(()));
        }
    }
    pub fn refresh(&mut self, ctx: &Context) {
        if self.lookup.is_none() {
            self.last_lookup = Some(Instant::now());
            self.lookup = Some(spawn(ctx, fetch_country));
        }
    }
    pub fn country_label(&self) -> &str {
        if self.lookup.is_some() {
            "Проверка…"
        } else {
            self.country.as_deref().unwrap_or("Не определена")
        }
    }
    pub fn testing(&self) -> bool {
        self.probe.is_some()
    }
    pub fn measure(&mut self, ctx: &Context) {
        if !self.testing() {
            self.measured = None;
            self.probe = Some(spawn(ctx, speed_test));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_country_code_is_retained() {
        assert_eq!(
            country_code("fl=123\nloc=DE\nhttp=h2\n").as_deref(),
            Some("DE")
        );
        for value in ["loc=XX", "loc=abc", "loc=12", "loc=US+", "<html>"] {
            assert_eq!(country_code(value), None);
        }
    }
    #[test]
    fn rates_use_elapsed_time_and_decimal_megabits() {
        assert_eq!(mbps(250000, Duration::from_secs(2)), 1.);
        assert_eq!(rate(0.002), "<0,01");
        assert_eq!(rate(4.5), "4,50");
    }
}
