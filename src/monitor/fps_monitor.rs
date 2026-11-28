/*
 * Copyright (C) 2026 yuki
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

use crate::{
    common::{DaemonEvent, FasMonitorRequest},
    monitor::sampling::{FrameClock, FrameSample},
    utils::get_ktime_ns,
};
use anyhow::{Context, Result};
use aya::{
    Ebpf, EbpfError,
    maps::{
        MapData, MapError, PerfEventArray, RingBuf,
        perf::{PerfEvent, PerfEventArrayBuffer},
    },
    programs::{
        UProbe,
        uprobe::{UProbeAttachLocation, UProbeAttachPoint, UProbeLinkId, UProbeScope},
    },
};
use log::{debug, info, warn};
use mio::{Events, Interest, Poll, Registry, Token, unix::SourceFd};
use std::{
    collections::BTreeMap,
    num::NonZeroU32,
    os::fd::AsRawFd,
    sync::mpsc::Sender,
    time::{Duration, Instant},
};
use tokio::sync::watch;

const LIBGUI_PATH: &str = "/system/lib64/libgui.so";

/// libgui attach points, ordered so that the first symbol the device actually
/// exports wins. `Surface::queueBuffer` changed shape twice, so a single name
/// only works on one release family:
///
/// 1-2. Android <= 16: `queueBuffer(ANativeWindowBuffer*, int[, SurfaceQueueBufferOutput*])`.
///      Exactly one of the two is compiled in; the build-time
///      `wb_platform_api_improvements` flag picks which.
/// 3.   Android 16 builds that merged the `sp<GraphicBuffer>` pointer cleanup.
/// 4.   Android 17: `queueBuffer(const sp<GraphicBuffer>&, const sp<Fence>&, SurfaceQueueBufferOutput*)`,
///      the overload `hook_queueBuffer` reaches for every frame.
/// 5.   Android 17: the `SurfaceQueueBufferInput` overload.
/// 6.   The `ANativeWindow::queueBuffer` entry itself, whose signature has been
///      stable since Android 8; a last resort for future releases that reshape
///      the `Surface::queueBuffer` overloads again.
///
/// Keep this list ordered: on Android 16 the Android 17 `sp<Fence>` overload
/// also exists but is not on the render path, so it must not be tried first.
const LIBGUI_SYMBOLS: &[&str] = &[
    "_ZN7android7Surface11queueBufferEP19ANativeWindowBufferi",
    "_ZN7android7Surface11queueBufferEP19ANativeWindowBufferiPNS_24SurfaceQueueBufferOutputE",
    "_ZN7android7Surface11queueBufferEONS_2spINS_13GraphicBufferEEEiPNS_24SurfaceQueueBufferOutputE",
    "_ZN7android7Surface11queueBufferERKNS_2spINS_13GraphicBufferEEERKNS1_INS_5FenceEEEPNS_24SurfaceQueueBufferOutputE",
    "_ZN7android7Surface11queueBufferERKNS_2spINS_13GraphicBufferEEERKNS_23SurfaceQueueBufferInputEPNS_24SurfaceQueueBufferOutputE",
    "_ZN7android7Surface16hook_queueBufferEP13ANativeWindowP19ANativeWindowBufferi",
];

enum Transport {
    Ring(RingBuf<MapData>),
    Perf {
        array: PerfEventArray<MapData>,
        buffers: BTreeMap<u32, PerfEventArrayBuffer<MapData>>,
    },
}

impl Transport {
    fn register(&mut self, registry: &Registry) -> Result<()> {
        if let Self::Ring(ring) = self {
            registry.register(
                &mut SourceFd(&ring.as_raw_fd()),
                Token(0),
                Interest::READABLE,
            )?;
        }
        self.refresh_cpus(registry)
    }

    fn refresh_cpus(&mut self, registry: &Registry) -> Result<()> {
        if let Self::Perf { array, buffers } = self {
            let online = aya::util::online_cpus().map_err(|(_, error)| error)?;
            let offline: Vec<_> = buffers
                .keys()
                .filter(|cpu| !online.contains(cpu))
                .copied()
                .collect();
            for cpu in offline {
                if let Some(buffer) = buffers.remove(&cpu) {
                    registry.deregister(&mut SourceFd(&buffer.as_raw_fd()))?;
                }
            }
            for cpu in online {
                if let std::collections::btree_map::Entry::Vacant(entry) = buffers.entry(cpu) {
                    let buffer = array
                        .open(cpu, Some(8))
                        .with_context(|| format!("open FPS perf buffer on CPU {cpu}"))?;
                    registry.register(
                        &mut SourceFd(&buffer.as_raw_fd()),
                        Token(cpu as usize + 1),
                        Interest::READABLE,
                    )?;
                    entry.insert(buffer);
                }
            }
        }
        Ok(())
    }

    fn drain(&mut self) -> (Vec<FrameSample>, u64) {
        let mut frames = Vec::new();
        let mut lost = 0;
        match self {
            Self::Ring(ring) => {
                while let Some(data) = ring.next() {
                    if let Some(frame) = FrameSample::decode(&data, &[]) {
                        frames.push(frame);
                    }
                }
            }
            Self::Perf { buffers, .. } => {
                for buffer in buffers.values_mut() {
                    buffer.for_each(|event| match event {
                        PerfEvent::Sample { head, tail } => {
                            if let Some(frame) = FrameSample::decode(head, tail) {
                                frames.push(frame);
                            }
                        }
                        PerfEvent::Lost { count } => lost += count,
                    });
                }
            }
        }
        // Perf buffers are per CPU; merge by kernel timestamp before computing
        // intervals for a render thread that migrated between cores.
        frames.sort_unstable_by_key(|frame| frame.ktime_ns);
        (frames, lost)
    }
}

struct FpsManager {
    bpf: Ebpf,
    transport: Transport,
    link: Option<UProbeLinkId>,
    clock: FrameClock,
}

fn ring_unsupported(error: &EbpfError) -> bool {
    matches!(error, EbpfError::MapError(MapError::CreateError { name, io_error })
        if name == "RING_BUF" && matches!(io_error.raw_os_error(),
            Some(libc::EINVAL) | Some(libc::EOPNOTSUPP) | Some(libc::ENOSYS)))
}

impl FpsManager {
    fn new() -> Result<Self> {
        let (mut bpf, use_ring) = match Ebpf::load(aya::include_bytes_aligned!(concat!(
            env!("OUT_DIR"),
            "/fps-ring.ebpf"
        ))) {
            Ok(bpf) => (bpf, true),
            Err(error) if ring_unsupported(&error) => {
                warn!("[FPS Monitor] RingBuf unavailable: {error:?}; trying PerfEventArray");
                let bpf = Ebpf::load(aya::include_bytes_aligned!(concat!(
                    env!("OUT_DIR"),
                    "/fps-perf.ebpf"
                )))
                .with_context(|| {
                    format!("load FPS perf fallback after RingBuf failure: {error:?}")
                })?;
                (bpf, false)
            }
            Err(error) => return Err(error).context("load FPS RingBuf object"),
        };
        let program: &mut UProbe = bpf
            .program_mut("handle_frame")
            .context("missing handle_frame")?
            .try_into()?;
        program.load().context("load FPS uprobe")?;
        let transport = if use_ring {
            Transport::Ring(
                bpf.take_map("RING_BUF")
                    .context("missing RING_BUF")?
                    .try_into()?,
            )
        } else {
            Transport::Perf {
                array: bpf
                    .take_map("FRAME_EVENTS")
                    .context("missing FRAME_EVENTS")?
                    .try_into()?,
                buffers: BTreeMap::new(),
            }
        };
        Ok(Self {
            bpf,
            transport,
            link: None,
            clock: FrameClock::default(),
        })
    }

    fn switch_pid(&mut self, new_pid: u32) -> Result<()> {
        let pid = NonZeroU32::new(new_pid).context("invalid FPS target PID")?;
        self.clock.reset(get_ktime_ns());
        let program: &mut UProbe = self
            .bpf
            .program_mut("handle_frame")
            .context("missing handle_frame")?
            .try_into()?;
        if let Some(link) = self.link.take() {
            program.detach(link).context("detach old FPS probe")?;
        }
        let scope = UProbeScope::OneProcess(pid);
        // Aya resolves the symbol against the device library before attaching, so
        // every candidate that the release does not export fails fast here.
        let mut last_error = None;
        for symbol in LIBGUI_SYMBOLS {
            match program.attach(
                UProbeAttachPoint::from(UProbeAttachLocation::from(*symbol)),
                LIBGUI_PATH,
                scope,
            ) {
                Ok(link) => {
                    self.link = Some(link);
                    info!("[FPS Monitor] Attached to PID {new_pid} via {symbol}");
                    return Ok(());
                }
                Err(error) => {
                    debug!(
                        "[FPS Monitor] libgui symbol {symbol} unusable for PID {new_pid}: {error}"
                    );
                    last_error = Some(error);
                }
            }
        }
        let error = match last_error {
            Some(error) => anyhow::Error::new(error),
            None => anyhow::anyhow!("no libgui attach point configured"),
        };
        Err(error).with_context(|| {
            format!(
                "attach FPS probe to PID {new_pid}: none of the {} libgui symbols resolved",
                LIBGUI_SYMBOLS.len()
            )
        })
    }
}

pub fn start_fps_loop(
    tx: Sender<DaemonEvent>,
    mut request: watch::Receiver<FasMonitorRequest>,
) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    while request.has_changed().is_ok() {
        // With no FAS target, wait without a timer, BPF object, or perf buffers.
        if runtime.block_on(request.wait_for(|state| state.fps_target.is_some())).is_err() {
            break;
        }
        if !run_fps_session(&tx, &mut request)? {
            break;
        }
        info!("[FPS Monitor] Released probe and buffers; waiting for a FAS target");
    }
    Ok(())
}

// Return true when the target goes idle and false when the scheduler exits.
fn run_fps_session(
    tx: &Sender<DaemonEvent>,
    request: &mut watch::Receiver<FasMonitorRequest>,
) -> Result<bool> {
    let mut manager = FpsManager::new()?;
    let mut poll = Poll::new()?;
    manager
        .transport
        .register(poll.registry())
        .context("register FPS event buffers")?;
    let backend = match &manager.transport {
        Transport::Ring(_) => "RingBuf",
        _ => "PerfEventArray",
    };
    info!("[FPS Monitor] {backend} initialized; waiting for target PID");
    let mut events = Events::with_capacity(64);
    let mut requested_target = None;
    let mut attached_target = None;
    let mut attach_failed = false;
    let mut next_attach = Instant::now();
    let mut next_cpu_refresh = Instant::now() + Duration::from_secs(1);
    while request.has_changed().is_ok() {
        let Some(target) = request.borrow_and_update().fps_target else {
            return Ok(true);
        };
        let now = Instant::now();
        if requested_target != Some(target) {
            requested_target = Some(target);
            next_attach = now;
            attach_failed = false;
        }
        if attached_target != Some(target) && now >= next_attach {
            if tx.send(DaemonEvent::FpsProbeUnavailable).is_err() {
                return Ok(false);
            }
            attached_target = None;
            match manager.switch_pid(target.pid) {
                Ok(()) => {
                    attached_target = Some(target);
                    attach_failed = false;
                }
                Err(error) if attach_failed => debug!("[FPS Monitor] {error:#}; retrying in 2 seconds"),
                Err(error) => {
                    warn!("[FPS Monitor] {error:#}; retrying in 2 seconds");
                    attach_failed = true;
                }
            }
            next_attach = now + Duration::from_secs(2);
        }
        if now >= next_cpu_refresh {
            manager.transport.refresh_cpus(poll.registry())?;
            next_cpu_refresh = now + Duration::from_secs(1);
        }
        if let Err(error) = poll.poll(&mut events, Some(Duration::from_millis(100))) {
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error).context("poll FPS event buffers");
        }
        let (frames, lost) = manager.transport.drain();
        if attached_target != Some(target) || request.borrow().fps_target != Some(target) {
            continue;
        }
        let ktime = get_ktime_ns();
        if lost > 0 {
            warn!("[FPS Monitor] Lost {lost} perf events; resetting frame baseline");
            manager.clock.reset(ktime);
        }
        for frame in frames {
            if frame.pid != target.pid {
                continue;
            }
            if let Some(frame_delta_ns) = manager.clock.ingest(frame.ktime_ns, ktime) {
                let sampled_at = Instant::now() - Duration::from_nanos(ktime - frame.ktime_ns);
                if tx
                    .send(DaemonEvent::FrameUpdate {
                        frame_delta_ns,
                        target,
                        sampled_at,
                    })
                    .is_err()
                {
                    return Ok(false);
                }
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_only_for_unsupported_ring_creation() {
        let error = |name: &str, errno| {
            EbpfError::MapError(MapError::CreateError {
                name: name.to_string(),
                io_error: std::io::Error::from_raw_os_error(errno),
            })
        };
        assert!(ring_unsupported(&error("RING_BUF", libc::EINVAL)));
        assert!(ring_unsupported(&error("RING_BUF", libc::EOPNOTSUPP)));
        assert!(!ring_unsupported(&error("RING_BUF", libc::EPERM)));
        assert!(!ring_unsupported(&error("RING_BUF", libc::ENOMEM)));
        assert!(!ring_unsupported(&error("OTHER", libc::EINVAL)));
    }

    #[test]
    fn libgui_attach_points_are_ordered_and_unique() {
        // Android <= 16 raw pointers first, then the Android 16 interim
        // `sp<GraphicBuffer>&&` form, then the Android 17 overloads. Reordering
        // these silently attaches to an overload that never runs: the Android 17
        // `sp<Fence>` symbol also exists on some Android 16 builds, but the
        // render path there calls the `sp<GraphicBuffer>&&` overload instead.
        let position = |needle: &str| {
            LIBGUI_SYMBOLS
                .iter()
                .position(|symbol| symbol.contains(needle))
                .unwrap_or_else(|| panic!("missing libgui candidate containing {needle}"))
        };
        assert!(position("P19ANativeWindowBufferi") < position("ONS_2spINS_13GraphicBufferEEE"));
        assert!(position("ONS_2spINS_13GraphicBufferEEE") < position("RKNS1_INS_5FenceEEE"));

        assert!(
            LIBGUI_SYMBOLS
                .iter()
                .all(|symbol| symbol.starts_with("_ZN7android7Surface"))
        );
        let mut unique = LIBGUI_SYMBOLS.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), LIBGUI_SYMBOLS.len());
    }
}
