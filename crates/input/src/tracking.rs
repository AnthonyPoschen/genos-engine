//! Local six-axis trackers. Translation is in centimetres and rotation in degrees.
use std::{
    net::{Ipv4Addr, UdpSocket},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub const AXES: [&str; 6] = ["X", "Y", "Z", "Yaw", "Pitch", "Roll"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    OpenTrack,
    LinuxTrack,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    pub camera: Option<&'static str>,
    pub source: Option<Source>,
    pub axes: [f32; 6],
    pub port_busy: bool,
    pub driver_missing: bool,
}

#[derive(Default)]
pub struct Tracker {
    open: Option<UdpSocket>,
    linux: Option<UdpSocket>,
    driver: Option<Child>,
    reading: Reading,
    next_scan: Option<Instant>,
    received: Option<Instant>,
}

fn camera(root: &Path) -> Option<&'static str> {
    std::fs::read_dir(root).ok()?.flatten().find_map(|entry| {
        let id = |name| std::fs::read_to_string(entry.path().join(name)).ok();
        if id("idVendor")?.trim() != "131d" {
            return None;
        }
        match id("idProduct")?.trim() {
            "0155" => Some("TrackIR 3"),
            "0156" => Some("TrackIR 4"),
            "0158" => Some("TrackIR 5"),
            _ if id("product")?.to_ascii_lowercase().contains("trackir") => Some("TrackIR"),
            _ => None,
        }
    })
}

fn decode(source: Source, packet: &[u8]) -> Option<[f32; 6]> {
    let mut axes = [0.; 6];
    match source {
        Source::OpenTrack => {
            if packet.len() != 48 {
                return None;
            }
            for (axis, bytes) in axes.iter_mut().zip(packet.chunks_exact(8)) {
                *axis = f64::from_le_bytes(bytes.try_into().ok()?) as f32;
            }
        }
        Source::LinuxTrack => {
            let mut fields = std::str::from_utf8(packet).ok()?.split_ascii_whitespace();
            for i in [3, 4, 5, 0, 1, 2] {
                axes[i] = fields.next()?.parse().ok()?;
                if i < 3 {
                    axes[i] *= 0.1;
                }
            }
            fields.next()?.parse::<u32>().ok()?;
            if fields.next().is_some() {
                return None;
            }
        }
    }
    axes.iter().all(|x| x.is_finite()).then_some(axes)
}

fn listen(port: u16) -> Option<UdpSocket> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).ok()?;
    socket.set_nonblocking(true).ok()?;
    Some(socket)
}

fn latest(socket: &UdpSocket, source: Source) -> Option<[f32; 6]> {
    let mut packet = [0; 256];
    let mut reading = None;
    for _ in 0..256 {
        let Ok(n) = socket.recv(&mut packet) else {
            break;
        };
        if let Some(axes) = decode(source, &packet[..n]) {
            reading = Some(axes);
        }
    }
    reading
}

impl Tracker {
    fn stop(&mut self) {
        if let Some(mut driver) = self.driver.take() {
            let _ = driver.kill();
            let _ = driver.wait();
        }
    }

    fn scan(&mut self, launch: bool) {
        self.reading.camera = camera(Path::new("/sys/bus/usb/devices"));
        self.open = self.open.take().or_else(|| listen(4242));
        self.linux = self.linux.take().or_else(|| listen(6543));
        self.reading.port_busy = self.open.is_none() || self.linux.is_none();
        if !launch || self.reading.camera.is_none() {
            self.stop();
            self.reading.driver_missing = false;
            return;
        }
        if let Some(child) = &mut self.driver {
            if matches!(child.try_wait(), Ok(None)) {
                return;
            }
            self.stop();
            self.reading.driver_missing = true;
        }
        if self.linux.is_some()
            && !self.reading.driver_missing
            && self.reading.source != Some(Source::LinuxTrack)
        {
            self.driver = Command::new("ltr_pipe")
                .args([
                    "--output-net-udp",
                    "--dst-host=127.0.0.1",
                    "--dst-port=6543",
                    "--format-default",
                ])
                .env("LC_ALL", "C")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()
                .ok();
            self.reading.driver_missing = self.driver.is_none();
        }
    }

    /// Receive unsolicited loopback streams. Launch LinuxTrack only on explicit request.
    pub fn poll(&mut self, launch: bool) -> Reading {
        self.poll_at(launch, Instant::now())
    }

    fn poll_at(&mut self, launch: bool, now: Instant) -> Reading {
        if self.next_scan.is_none_or(|scan| now >= scan) {
            self.scan(launch);
            self.next_scan = Some(now + Duration::from_secs(2));
        }
        if self
            .received
            .is_some_and(|last| now.duration_since(last) >= Duration::from_millis(250))
        {
            self.reading.source = None;
            self.reading.axes = [0.; 6];
            self.received = None;
        }
        let open = self
            .open
            .as_ref()
            .and_then(|s| latest(s, Source::OpenTrack));
        let linux = self
            .linux
            .as_ref()
            .and_then(|s| latest(s, Source::LinuxTrack));
        let mut streams = [(Source::OpenTrack, open), (Source::LinuxTrack, linux)];
        if launch {
            streams.reverse();
        }
        for (source, sample) in streams {
            if let Some(axes) = sample {
                self.reading.source = Some(source);
                self.reading.axes = axes;
                self.received = Some(now);
                break;
            }
            if self.reading.source == Some(source) {
                break;
            }
        }
        self.reading
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loopback_streams_report_six_axes_and_release_after_loss() {
        let now = Instant::now();
        let mut tracker = Tracker::default();
        tracker.next_scan = Some(now + Duration::from_secs(10));
        tracker.open = listen(0);
        tracker.linux = listen(0);
        let send = listen(0).unwrap();
        let target = tracker.open.as_ref().unwrap().local_addr().unwrap();
        let packet = [1., -2., 3., 45., -20., 15.].map(f64::to_le_bytes).concat();
        send.send_to(&packet, target).unwrap();
        send.send_to(&packet[..47], target).unwrap();
        send.send_to(&[255; 48], target).unwrap();
        let sample = tracker.poll_at(false, now);
        assert_eq!(sample.source, Some(Source::OpenTrack));
        assert_eq!(sample.axes, [1., -2., 3., 45., -20., 15.]);
        let later = now + Duration::from_millis(300);
        assert_eq!(tracker.poll_at(false, later).axes, [0.; 6]);
        let target = tracker.linux.as_ref().unwrap().local_addr().unwrap();
        send.send_to(b"45\t-20\t15\t10\t-20\t30\t457\n", target)
            .unwrap();
        let ltr = tracker.poll_at(false, later);
        assert_eq!(ltr.source, Some(Source::LinuxTrack));
        assert_eq!(ltr.axes, sample.axes);
    }

    #[test]
    fn trackir_usb_hotplug_is_distinct_from_live_pose() {
        let root = std::env::temp_dir().join(format!("genos-usb-{}", std::process::id()));
        let device = root.join("1-2");
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("idVendor"), "131d\n").unwrap();
        std::fs::write(device.join("idProduct"), "0158\n").unwrap();
        assert_eq!(camera(&root), Some("TrackIR 5"));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(camera(&root), None);
    }
}
