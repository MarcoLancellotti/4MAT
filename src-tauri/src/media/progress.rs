use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Track {
    bytes: u64,
    size: Option<f64>,
    estimated: bool,
    fragments: Option<f64>,
    speed: Option<f64>,
    complete: bool,
    detail: Option<&'static str>,
}

impl Track {
    pub(super) fn new(format: &Value) -> Self {
        Self {
            size: positive(&format["size"]),
            estimated: format["estimated"] == true,
            ..Self::default()
        }
    }

    pub(super) fn update(&mut self, line: &[u8], previous: u64) -> bool {
        let Some(data) = line
            .strip_prefix(b"4MAT:")
            .and_then(|payload| serde_json::from_slice::<Value>(payload).ok())
        else {
            return false;
        };
        let Some(bytes) = data["downloaded_bytes"].as_u64() else {
            return false;
        };
        self.bytes = bytes;
        if bytes < previous {
            self.detail = Some("La source reprend uniquement depuis le début.");
        }
        if let Some(size) = positive(&data["total_bytes"]) {
            self.size = Some(size);
            self.estimated = false;
        } else if (self.estimated || self.size.is_none())
            && let Some(size) = positive(&data["total_bytes_estimate"])
        {
            self.size = Some(size);
            self.estimated = true;
        }
        if let Some(count) = positive(&data["fragment_count"])
            && let Some(index) = data["fragment_index"].as_u64()
        {
            self.fragments = Some(if index == 0 {
                self.size
                    .map_or(0.0, |size| (bytes as f64 / size).min(1.0 / count))
            } else {
                index as f64 / count
            });
        }
        self.speed = positive(&data["speed"]);
        true
    }

    pub(super) fn resuming(&mut self) {
        self.detail = Some("Tentative de reprise du fichier partiel…");
    }

    pub(super) fn finish(&mut self, bytes: u64) {
        *self = Self {
            bytes,
            size: Some(bytes as f64),
            complete: true,
            ..Self::default()
        };
    }

    fn fraction(&self) -> Option<f64> {
        let by_size = self.size.map(|size| self.bytes as f64 / size);
        if self.complete {
            Some(1.0)
        } else if self.estimated {
            self.fragments.or(by_size)
        } else {
            by_size.or(self.fragments)
        }
    }
}

fn positive(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite() && *n > 0.0)
}

#[derive(Default)]
pub(crate) struct TransferRate {
    sample: Option<(std::time::Instant, u64)>,
    last_change: Option<std::time::Instant>,
    last_bytes: u64,
    cadence: f64,
    speed: Option<f64>,
}

impl TransferRate {
    // Fast HTTP transfers lose their numeric estimate first. Allow for the
    // observed interval between fragments when a source reports in bursts.
    fn fresh_seconds(&self) -> f64 {
        (1.8 * self.cadence + 0.25).clamp(1.6, 5.0)
    }

    fn wait_seconds(&self) -> f64 {
        (2.4 * self.cadence).clamp(5.0, 10.0)
    }

    pub(crate) fn measure(&mut self, data: &mut Value) {
        self.measure_at(data, std::time::Instant::now());
    }

    fn measure_at(&mut self, data: &mut Value, now: std::time::Instant) {
        let bytes = data["bytes"].as_u64().unwrap_or(0);
        let last = *self.last_change.get_or_insert(now);
        if bytes != self.last_bytes {
            let gap = now.duration_since(last).as_secs_f64();
            let waited = gap >= self.wait_seconds();
            let stale_rate = self.speed.is_some() && gap >= self.fresh_seconds();
            if let Some((at, previous)) = self.sample
                && bytes > previous
                && !waited
                && !stale_rate
            {
                let dt = now.duration_since(at).as_secs_f64();
                if dt >= 0.15 {
                    let recent = (bytes - previous) as f64 / dt;
                    let weight = 1.0 - (-dt / 2.5).exp();
                    self.speed = Some(
                        self.speed
                            .map_or(recent, |old| old + weight * (recent - old)),
                    );
                    self.sample = Some((now, bytes));
                }
            } else {
                // Initial bytes, a restarted file or a gap establish a fresh baseline.
                self.sample = Some((now, bytes));
                self.speed = None;
            }
            if self.last_bytes > 0 && bytes > self.last_bytes && !waited {
                self.cadence = (0.85 * self.cadence).max(gap);
            }
            self.last_bytes = bytes;
            self.last_change = Some(now);
        }
        let speed = self.speed;
        data["speed"] = json!(speed);
        data["eta"] = json!(
            positive(&data["total"])
                .zip(speed)
                .map(|(size, rate)| (size - bytes as f64).max(0.0) / rate)
        );
        data["waitingForData"] = json!(false);
        self.expire(data, now);
    }

    pub(crate) fn expire(&self, data: &mut Value, now: std::time::Instant) -> bool {
        let Some(last) = self.last_change else {
            return false;
        };
        let age = now.duration_since(last).as_secs_f64();
        let waiting = age >= self.wait_seconds();
        let stale =
            age >= self.fresh_seconds() && (!data["speed"].is_null() || !data["eta"].is_null());
        if stale || data["waitingForData"].as_bool().unwrap_or(false) != waiting {
            data["waitingForData"] = json!(waiting);
            if stale {
                data["speed"] = Value::Null;
                data["eta"] = Value::Null;
            }
            return true;
        }
        false
    }
}

pub(super) fn event(tracks: &[Track]) -> Value {
    let bytes = tracks
        .iter()
        .fold(0u64, |sum, t| sum.saturating_add(t.bytes));
    let total = tracks
        .iter()
        .map(|t| t.size)
        .sum::<Option<f64>>()
        .filter(|t| *t >= bytes as f64);
    let exact = total.is_some() && tracks.iter().all(|t| !t.estimated);
    let active_track = if total.is_none() {
        tracks
            .iter()
            .position(|t| !t.complete && t.fraction().is_some())
    } else {
        None
    };
    let percent = total.map(|size| bytes as f64 * 100.0 / size).map(|p| {
        p.clamp(
            0.0,
            if tracks.iter().all(|t| t.complete) {
                100.0
            } else {
                99.0
            },
        )
    });
    let speed = tracks.iter().filter_map(|t| t.speed).sum::<f64>();
    let eta = total
        .filter(|_| speed > 0.0)
        .map(|size| (size - bytes as f64) / speed);
    json!({
        "state": "downloading",
        "bytes": bytes,
        "total": total,
        "percent": percent,
        "estimated": !exact && percent.is_some(),
        "track": active_track.filter(|_| tracks.len() > 1),
        "speed": (speed > 0.0).then_some(speed),
        "eta": eta,
        "detail": tracks.iter().filter_map(|t| t.detail).next(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn new_bytes_after_a_stall_do_not_reuse_the_old_speed() {
        let mut rate = TransferRate::default();
        let start = Instant::now();
        let mut sample = json!({"bytes":100,"total":1000,"speed":9999,"eta":0.1});
        rate.measure_at(&mut sample, start);
        assert!(sample["eta"].is_null());
        sample["bytes"] = json!(200);
        rate.measure_at(&mut sample, start + Duration::from_millis(250));
        assert_eq!(sample["speed"], 400.0);
        // A duplicate report must not restart either inactivity deadline.
        rate.measure_at(&mut sample, start + Duration::from_millis(1200));
        assert!(rate.expire(&mut sample, start + Duration::from_millis(1900)));
        assert!(sample["speed"].is_null() && sample["eta"].is_null());
        assert_eq!(sample["waitingForData"], false);
        assert!(!rate.expire(&mut sample, start + Duration::from_secs(3)));
        assert!(rate.expire(&mut sample, start + Duration::from_millis(5250)));
        assert_eq!(sample["waitingForData"], true);
        sample["bytes"] = json!(201);
        rate.measure_at(&mut sample, start + Duration::from_secs(7));
        assert!(sample["speed"].is_null() && sample["eta"].is_null());
        assert_eq!(sample["waitingForData"], false);
        sample["bytes"] = json!(221);
        rate.measure_at(&mut sample, start + Duration::from_secs(8));
        assert_eq!(sample["speed"], 20.0);
        assert_eq!(sample["eta"], 38.95);
    }

    #[test]
    fn spaced_fragments_keep_a_fresh_rate_without_inventing_an_unknown_eta() {
        let start = Instant::now();
        let mut rate = TransferRate::default();
        let mut sample = json!({"bytes":100,"total":null});
        for i in 0..5 {
            let now = start + Duration::from_secs(2 * i);
            sample["bytes"] = json!(100 * (i + 1));
            rate.measure_at(&mut sample, now);
            if i > 0 {
                assert_eq!(sample["speed"], 50.0);
                assert!(sample["eta"].is_null());
                assert!(!rate.expire(&mut sample, now + Duration::from_millis(1950)));
            }
        }
    }
}
