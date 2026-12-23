//! One optional, fixed-width report per second on an existing workspace lease.
//! The worker cannot supply a session id, an owner, a scope or any text.

use std::io;

use akash_proto::{MachineOwner, MachineScope, WorkloadReading};

pub(super) const SIZE: usize = 20;

#[derive(Clone, Copy)]
pub(super) struct Report {
    pub at_ms: i64,
    pub processor_percent: Option<f32>,
    pub resident_bytes: Option<u64>,
}

impl Report {
    #[cfg(any(feature = "pty-worker", test))]
    pub(super) fn encode(self) -> [u8; SIZE] {
        let mut frame = [0; SIZE];
        let share = self
            .processor_percent
            .map_or(u16::MAX, |p| (p * 100.0).round() as u16);
        frame[..2].copy_from_slice(b"M1");
        frame[2..4].copy_from_slice(&share.to_be_bytes());
        frame[4..12].copy_from_slice(&self.at_ms.to_be_bytes());
        frame[12..].copy_from_slice(&self.resident_bytes.unwrap_or(u64::MAX).to_be_bytes());
        frame
    }

    fn decode(frame: &[u8]) -> Option<Self> {
        if frame.len() != SIZE || &frame[..2] != b"M1" {
            return None;
        }
        let processor_percent = match u16::from_be_bytes(frame[2..4].try_into().ok()?) {
            u16::MAX => None,
            n @ 0..=10_000 => Some(f32::from(n) / 100.0),
            _ => return None,
        };
        let at_ms = i64::from_be_bytes(frame[4..12].try_into().ok()?);
        let bytes = u64::from_be_bytes(frame[12..].try_into().ok()?);
        Some(Self {
            at_ms,
            processor_percent,
            resident_bytes: (bytes != u64::MAX).then_some(bytes),
        })
    }
}

#[derive(Default)]
pub(super) struct Inbox {
    tail: [u8; SIZE],
    filled: usize,
    latest: Option<Report>,
}

impl Inbox {
    pub(super) fn read(
        &mut self,
        owner: &MachineOwner,
        now_ms: i64,
        receive: impl FnOnce(&mut [u8]) -> io::Result<usize>,
    ) -> Option<WorkloadReading> {
        // A single nonblocking read bounds work even if the peer floods the
        // stream. Keep only the newest complete report and any trailing bytes.
        let mut buf = [0; SIZE * 512];
        buf[..self.filled].copy_from_slice(&self.tail[..self.filled]);
        match receive(&mut buf[self.filled..]) {
            Ok(0) => self.latest = None,
            Ok(n) => {
                let end = self.filled + n;
                self.filled = end % SIZE;
                let complete = end - self.filled;
                self.tail[..self.filled].copy_from_slice(&buf[complete..end]);
                if complete > 0 {
                    self.latest = Report::decode(&buf[complete - SIZE..complete]);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => self.latest = None,
        }
        let report = self.latest?;
        if !(0..=3000).contains(&now_ms.checked_sub(report.at_ms)?)
            || (report.processor_percent.is_none() && report.resident_bytes.is_none())
        {
            self.latest = None;
            return None;
        }
        Some(WorkloadReading {
            owner: owner.clone(),
            scope: MachineScope::WorkspaceContainer,
            at_ms: report.at_ms,
            processor_percent: report.processor_percent,
            resident_bytes: report.resident_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akash_proto::SessionId;
    use std::io::Read;

    #[test]
    fn report_fragments_never_change_ownership_and_old_or_invalid_data_expires() {
        let mut inbox = Inbox::default();
        let owner = MachineOwner::Terminal {
            session_id: SessionId("session".into()),
        };
        let first = Report {
            at_ms: 100,
            processor_percent: None,
            resident_bytes: Some(4700),
        };
        let next = Report {
            at_ms: 1100,
            processor_percent: Some(0.0),
            resident_bytes: None,
        };
        let bytes = [first.encode(), next.encode()].concat();
        let mut read = |mut input: &[u8], now| {
            inbox.read(&owner, now, |buf| {
                if input.is_empty() {
                    return Err(io::ErrorKind::WouldBlock.into());
                }
                input.read(buf)
            })
        };
        assert!(read(&bytes[..13], 140).is_none());
        let a = read(&bytes[13..25], 140).unwrap();
        assert_eq!(a.owner, owner);
        assert_eq!(a.scope, MachineScope::WorkspaceContainer);
        assert_eq!(a.processor_percent, None);
        assert_eq!(a.resident_bytes, Some(4700));
        let b = read(&bytes[25..], 1150).unwrap();
        assert_eq!(b.processor_percent, Some(0.0));
        assert_eq!(b.resident_bytes, None);
        assert_eq!(read(&[], 2100), Some(b.clone()));
        assert_eq!(read(&[], 4500), None);
        assert_eq!(read(&bytes, 1200), Some(b));
        let mut bad = next.encode();
        bad[2..4].copy_from_slice(&10_001_u16.to_be_bytes());
        assert!(read(&bad, 1200).is_none());
        assert!(read(&[1; SIZE], 1200).is_none());
        assert!(read(&bytes, 1000).is_none());
    }
}
