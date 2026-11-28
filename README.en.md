[阅读中文文档](README.md)

# yumi - Intelligent CPU Scheduling Controller

<div align="center">

[![Android](https://img.shields.io/badge/platform-Android-3DDC84.svg?style=for-the-badge&logo=android)](https://developer.android.com/)
[![Rust](https://img.shields.io/badge/core-Rust-%23dea584.svg?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![eBPF](https://img.shields.io/badge/probe-eBPF-FF6B6B.svg?style=for-the-badge)](https://ebpf.io/)
[![WebUI](https://img.shields.io/badge/UI-WebUI-4FC08D.svg?style=for-the-badge&logo=html5)](https://developer.mozilla.org/en-US/docs/Web/HTML)
[![AArch64](https://img.shields.io/badge/arch-AArch64-FF6B6B.svg?style=for-the-badge)](https://en.wikipedia.org/wiki/AArch64)
[![Root Required](https://img.shields.io/badge/Root-Required-FF5722.svg?style=for-the-badge)](https://magiskmanager.com/)

**🚀 Intelligent CPU Scheduling System — eBPF Kernel-Level Monitoring + High-Performance Rust Daemon + PID-Controlled FAS Frame-Aware Scheduling + CPU Load Governor**

</div>

-----

## 📋 About The Project

**yumi** is a powerful Android CPU scheduling control system, consisting of a lightweight **WebUI** management interface and a high-performance **Rust daemon (yumi)**. The system uses **eBPF** kernel probes to collect CPU scheduling events and rendering frame data in real time. Combined with an advanced **PID controller** and **CPU Load Governor (CLG)**, it dynamically adjusts CPU frequency for different usage scenarios to achieve the optimal balance between performance and power efficiency. The built-in **FAS (Frame Aware Scheduling)** engine analyzes game frame times in real time to dynamically adjust CPU frequency on a per-frame basis, maximizing power savings while maintaining smooth gameplay.

### ✨ Key Features

  * 🔄 **Smart Dynamic Mode Switching** — Automatically adjusts performance modes based on the current foreground application.
  * 🎯 **FAS Frame-Aware Scheduling** — Built-in PID controller + frame time analysis engine for per-frame dynamic frequency scaling, balancing smoothness and power in gaming scenarios.
  * 📊 **eBPF Kernel-Level Monitoring** — Zero-overhead CPU utilization and frame rate collection via `sched_switch` tracepoint and `queueBuffer` uprobe.
  * ⚡ **CPU Load Governor (CLG)** — Per-cluster CPU frequency ranges based on real-time eBPF load data for everyday non-gaming use.
  * 🌡️ **Temperature-Aware Throttling** — Reads CPU temperature sensors in real time, automatically throttling when thresholds are exceeded.
  * 🌙 **Smart Screen-Off Power Saving** — Automatically enters Doze mode when the screen is off, enforcing a low performance ceiling for maximum power savings.
  * 🌐 **Lightweight WebUI** — No extra app required; manage all scheduling settings directly from your browser.
  * 📱 **App Rule Management** — Set dedicated performance strategies for different applications, with per-app frame rate gear and margin support.
  * 🔧 **Highly Configurable** — YAML configuration files support deep customization with hot-reload — no restart needed.
  * 🌍 **Multi-Language Support** — Fluent-based i18n internationalization system, supporting Chinese and English log output.

## 🔧 System Requirements

  * **Android Version**: Android 8.0 (API 26) and above.
  * **Architecture Support**: ARM64 (AArch64).
  * **Permissions Required**: Root access.
  * **Kernel Requirements**: eBPF support (`CONFIG_BPF`, `CONFIG_BPF_SYSCALL`, etc.).

## 🏗️ System Architecture

yumi uses a **Monitor + Scheduler** dual-thread architecture, decoupling data collection from scheduling decisions via an `mpsc` event channel:

```
┌─────────────────────────────────────────────────────┐
│                  Monitor Thread Group                 │
│                                                      │
│  ┌──────────────┐  ┌──────────────┐  ┌────────────┐ │
│  │ app_detect   │  │ fps_monitor  │  │ cpu_monitor │ │
│  │ (Cgroup)     │  │ (eBPF uprobe)│  │(eBPF trace)│ │
│  └──────┬───────┘  └──────┬───────┘  └─────┬──────┘ │
│         │                 │                 │        │
│         │     ┌───────────┴─────────────────┘        │
│         │     │   DaemonEvent (mpsc channel)         │
└─────────┼─────┼──────────────────────────────────────┘
          │     │
          ▼     ▼
┌─────────────────────────────────────────────────────┐
│              Scheduler IPC Thread                     │
│                                                      │
│  ┌──────────────┐  ┌──────────────┐                  │
│  │ FAS Controller│  │ CLG Governor │                  │
│  │ (Gaming)      │  │ (Daily use)  │                  │
│  └──────────────┘  └──────────────┘                  │
│               ▼                                      │
│     sysfs Frequency Write (FastWriter)               │
└─────────────────────────────────────────────────────┘
```

### Event Bus

The system uses five core events to drive scheduling decisions:

| Event | Source | Description |
| :--- | :--- | :--- |
| `ModeChange` | app_detect | Mode change triggered by foreground app switch; carries package name, PID, mode, and temperature. |
| `FrameUpdate` | fps_monitor (eBPF) | Triggered on each frame render completion; carries frame interval (nanosecond precision). |
| `SystemLoadUpdate` | cpu_monitor (eBPF) | Triggered every 200ms; carries per-core utilization and foreground app's heaviest thread utilization. |
| `ScreenStateChange` | screen_detect | Screen on/off events. |
| `ConfigReload` | config_watcher | Configuration file change events. |

## 🎯 Performance Modes

yumi offers five performance modes:

| Mode | Icon | Characteristics | Use Case |
| :--- | :--- | :--- | :--- |
| **Powersave** | 🔋 | Maximizes battery life; CLG with low performance ceiling. | Standby, light use, reading. |
| **Balance** | ⚖️ | CLG adaptive frequency scaling; optimal balance between performance and power. | Daily use, social apps. |
| **Performance** | ⚡ | CLG high-responsiveness configuration; prioritizes performance. | Large applications, light gaming. |
| **Fast** | 🚀 | CLG maximum performance output. | Heavy tasks, performance testing. |
| **FAS (Frame-Aware Scheduling)** | 🎯 | PID controller analyzes frame times in real time; per-frame dynamic frequency scaling with automatic gear switching. | Gaming — balances smoothness and power saving. |

### CLG (CPU Load Governor) Overview

CLG uses CPU utilization from eBPF, EMA smoothing, rate limits, and a headroom factor to set a frequency ceiling for each cluster. In the WebUI’s Detailed Config view, each CLG mode and FAS can set Frequency steps below target (`freq_range_steps_below`). CLG defaults to two steps and FAS defaults to one. A value of 0 uses only the target frequency. The available frequency steps and performance floor bound the lower limit. By default, Fast mode sets its floor equal to its ceiling, allowing only the top frequency step.

In the WebUI's Detailed Config view, each CLG mode and FAS can select a CPU governor. The YAML keys are each mode's `cpu_load_governor.governor` in `config.yaml` and `fas_rules.governor` in `rules.yaml`. CLG defaults to the governor active before Yumi took control. FAS defaults to `schedutil`, which selects frequencies within the range based on load. FAS keeps the original governor if the device lacks support or the configuration explicitly selects `system`.

When the screen is off, the system automatically enters **Doze mode**, where CLG is reconfigured with extreme power-saving parameters (performance ceiling locked to 40%, extremely sluggish frequency ramp-up, instant ramp-down), dramatically reducing standby power consumption.

## 🌐 WebUI Management Interface

yumi includes a lightweight built-in WebUI. All management operations can be performed through a browser — no extra app installation needed.

  * **Mode Switching** — Switch performance modes in real time.
  * **App Rule Management** — Configure dedicated performance strategies for different apps.
  * **Configuration Editing** — Edit YAML configuration files online.
  * **Log Viewer** — View yumi daemon logs in real time.

-----

### 🛠️ Scheduling Core (yumi)

The core of yumi is driven by a Rust daemon, **yumi**. It uses eBPF kernel probes for zero-overhead data collection, achieving efficient performance control with extremely low resource consumption.

#### Core Features

  * **High-Performance Rust Implementation**: Extremely low system resource usage and minimal power consumption.
  * **eBPF Kernel-Level Monitoring**: Precisely collects per-core CPU utilization and thread runtime via `sched_switch` tracepoint; captures rendering frame intervals with zero overhead via `queueBuffer` uprobe.
  * **Real-time Configuration Monitoring**: Supports hot-reloading for `config.yaml` and `rules.yaml`, allowing mode switches without a reboot.
  * **Built-in FAS Engine**: PID controller-driven frame-aware scheduling with automatic capacity weight detection, per-app configuration, and CPU utilization-assisted frequency scaling.
  * **CLG Load Governor**: Per-cluster CPU frequency ranges based on real-time eBPF load data.
  * **Multi-Language Internationalization**: Fluent-based i18n system supporting Chinese and English log output.

#### Feature Modules

| Feature Module | Description |
| :--- | :--- |
| **eBPF CPU Monitor** | Collects per-core idle/busy time and thread runtime via `sched_switch` tracepoint, with real-time state compensation (compensating for tasks currently executing but not yet triggering a context switch). |
| **eBPF FPS Monitor** | Captures frame submission events via `queueBuffer` uprobe, with kernel-side PID filtering and zero-copy perf event transport to userspace. |
| **FAS Frame-Aware Scheduling** | PID controller-driven; analyzes frame intervals in real time and maps them to CPU frequency via perf_index (0.0–1.0) for per-frame dynamic frequency scaling. |
| **CLG Load Governor** | Adaptive frequency scaling based on real-time eBPF load data, with independent per-cluster control and up/down rate limiting. |
| **CPU Frequency Control** | Per-cluster sysfs frequency limits with in-range frequency selection by the kernel governor. |
| **Auto Capacity Weight** | Runtime detection of each core cluster's `cpu_capacity` to automatically compute capacity_weight — no manual core architecture configuration needed. |
| **Smart Screen-Off Power Saving** | Auto-enters Doze mode when screen is off with CLG forced into extreme power-saving configuration; auto-restores on screen on. |
| **Temperature-Aware Throttling** | Real-time CPU temperature monitoring; limits FAS performance ceiling when threshold is exceeded. |
| **I/O Scheduler Optimization** | Iterates over all block devices with customizable I/O schedulers, read-ahead size, merge policy, and iostats parameters. |
| **Screen State Detection** | Monitors power/backlight events via Netlink uevent — zero-polling screen on/off detection. |
| **Foreground App Detection** | Reads `top-app` cgroup process list with non-blocking debounce; automatically filters IMEs and system processes. |

-----

### 🎯 FAS Frame-Aware Scheduling — In Depth

FAS (Frame Aware Scheduling) is yumi's built-in frame-aware dynamic frequency scaling engine, designed specifically for gaming scenarios. Unlike traditional static modes, FAS precisely controls CPU frequency through a PID controller that analyzes the rendering time of every frame in real time, minimizing power consumption while ensuring smoothness.

#### How It Works

The FAS engine maintains a **perf_index** (performance index, range 0.0–1.0) and adjusts it via a PID controller based on real-time frame time feedback:

  * **A frame exceeds its time budget** → FAS considers raising the frequency ceiling according to the latest foreground CPU load
  * **Frames meet their time budget** → FAS can lower the range while the kernel governor selects the frequency
  * **perf_index is mapped to actual frequency steps for each core cluster via capacity_weight**

The PID controller uses three configurable coefficients (kp, ki, kd) to control proportional, integral, and derivative responses respectively. The integral term features a leak mechanism to prevent saturation, and the derivative term uses low-pass filtering to suppress noise.

#### Core Mechanisms

  * **Automatic Frame Rate Gear Switching**: Supports multiple frame rate targets (e.g., 30/60/90/120/144 fps) with automatic up/downshift based on actual rendering capability. Before downshifting, the engine first attempts a boost to confirm whether a downshift is truly necessary, preventing false downshifts. Supports low-perf stable-framerate upgrades and extreme framerate native gear detection.
  * **CPU Load-Assisted Ceiling Increases** use the latest utilization of the busiest foreground thread to scale the response to a late frame. Low utilization holds the ceiling, and high utilization allows the full increase. Missing or stale samples fall back to frame timing.
  * **Ceiling Increase Verification** checks frame times after a higher ceiling takes effect. If frames remain over budget and average frame time improves by less than 5%, FAS reverts the increase and waits 2 seconds before retrying.
  * **Auto Capacity Weight Detection**: Reads each core cluster's `cpu_capacity` at runtime and automatically computes capacity_weight (higher weight for big cores) — no manual core architecture configuration needed.
  * **Per-App Configuration**: Supports individual frame rate gear lists and frame rate margins for each game, with runtime dynamic matching to the nearest gear.
  * **Loading Scene Detection**: Automatically identifies game loading screens (sustained heavy frames). Upon entering loading state, it locks to mid-to-high frequencies and resumes normal scheduling with protection after loading ends.
  * **Frequency Hysteresis**: Hysteresis bands are set between adjacent frequency steps to prevent rapid toggling at boundaries.
  * **Jank Cooldown**: After a severe frame drop, the engine enters a cooldown period during which it maintains a higher frequency to avoid triggering a chain of stutters. Jank response intensity increases exponentially with consecutive drops.
  * **Frequency Verification & Recovery**: Periodically reads back actual frequency to detect external overrides (e.g., thermal throttling), automatically unmounts and rewrites.
  * **Windowed Mode Support**: FAS state supports suspend/resume (5-second grace period). After a brief interruption, scheduling can resume quickly without re-initialization.
  * **perf_floor Deadlock Rescue**: Detects situations where perf_index is stuck at the floor for extended periods while frame rate is severely insufficient, automatically resetting to cold-boot performance level.

#### FAS Configuration (`rules.yaml`)

FAS parameters are configured in the `fas_rules` section of `rules.yaml`:

```yaml
fas_rules:
  governor: schedutil
  freq_range_steps_below: 1
  fps_gears: [30.0, 60.0, 90.0, 120.0, 144.0]
  fps_margin: 3.0

  pid:
    kp: 0.05
    ki: 0.01
    kd: 0.006

  auto_capacity_weight: true

  perf_floor: 0.22
  perf_ceil: 1.0
  perf_init: 0.45
  perf_cold_boot: 0.85
  freq_hysteresis: 0.015

  heavy_frame_threshold_ms: 150.0
  loading_cumulative_ms: 2500.0
  loading_normal_tolerance: 3
  loading_perf_floor: 0.60
  loading_perf_ceiling: 0.70
  post_loading_ignore_frames: 5
  post_loading_perf: 0.65
  post_loading_downgrade_guard: 90

  upgrade_confirm_frames: 60
  downgrade_confirm_frames: 90
  upgrade_cooldown_after_downgrade: 90
  gear_dampen_frames: 60
  downgrade_boost_perf_inc: 0.18
  downgrade_boost_duration: 45

  fast_decay_frame_threshold: 75
  fast_decay_perf_threshold: 0.70
  fast_decay_max_step: 0.022
  fast_decay_min_step: 0.004

  jank_cooldown_frames: 15
  max_inc_damped: 0.045
  max_inc_normal: 0.075
  damped_perf_cap: 0.92

  app_switch_gap_ms: 3000.0
  app_switch_resume_perf: 0.60
  freq_force_reapply_interval: 30
  verify_freq_interval_secs: 3
  fixed_max_frame_ms: 500.0
  cold_boot_ms: 3500

  per_app_profiles:
    "com.miHoYo.GenshinImpact":
      target_fps: [30, 60]
      fps_margin: 4.0
    "com.tencent.tmgp.sgame":
      target_fps: [60, 90, 120]
      fps_margin: 3.0
```

**Key Parameter Reference:**

| Parameter | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `fps_gears` | float[] | [30,60,90,120,144] | Supported frame rate gear list; FAS automatically switches between these levels. |
| `fps_margin` | string | "3.0" | Frame rate margin (fps). EMA budget = 1000 / (target − margin), providing a tolerance buffer. |
| `pid.kp / ki / kd` | float | 0.050/0.010/0.006 | PID controller proportional, integral, and derivative coefficients. |
| `auto_capacity_weight` | bool | true | Whether to auto-detect core cluster capacity weights. When disabled, uses manually configured `cluster_profiles`. |
| `freq_range_steps_below` | int | 1 | Maximum steps below the target frequency. Set to 0 to use only the target frequency. |
| `perf_floor` | float | 0.22 | Minimum perf_index (dynamically raised for high-refresh games). |
| `perf_ceil` | float | 1.0 | Maximum perf_index. |
| `perf_init` | float | 0.45 | Initial perf_index on normal startup. |
| `perf_cold_boot` | float | 0.85 | perf_index during cold boot period (first 3.5 seconds). |
| `freq_hysteresis` | float | 0.015 | Frequency hysteresis coefficient, preventing frequent toggling between adjacent steps. |
| `heavy_frame_threshold_ms` | float | 150.0 | Heavy frame threshold (ms). Frames exceeding this value are treated as loading frames. |
| `loading_cumulative_ms` | float | 2500.0 | Enters loading state when cumulative heavy frame duration exceeds this value. |
| `post_loading_perf` | float | 0.65 | perf_index after loading ends. |
| `core_temp_threshold` | float | 0.0 | Temperature throttling threshold (°C). 0 = disabled. |
| `core_temp_throttle_perf` | float | 0.70 | Performance ceiling during temperature throttling. |
| `upgrade_confirm_frames` | int | 60 | Consecutive frames meeting target before gear upgrade is executed. |
| `downgrade_confirm_frames` | int | 90 | Consecutive frames below target before gear downgrade is executed. |
| `upgrade_cooldown_after_downgrade` | int | 90 | Upgrade cooldown frames after a downgrade, preventing gear oscillation. |
| `gear_dampen_frames` | int | 60 | Dampen frames after gear switch; no new gear switch during this period. |
| `downgrade_boost_perf_inc` | float | 0.18 | Emergency perf boost increment before a downgrade. |
| `downgrade_boost_duration` | int | 45 | Duration (frames) of the emergency boost before a downgrade. |
| `fast_decay_frame_threshold` | int | 75 | Consecutive normal frames threshold to trigger fast decay. |
| `fast_decay_perf_threshold` | float | 0.70 | Perf threshold below which fast decay is suppressed. |
| `fast_decay_max_step` | float | 0.022 | Maximum fast decay step size. |
| `fast_decay_min_step` | float | 0.004 | Minimum fast decay step size. |
| `jank_cooldown_frames` | int | 15 | Jank cooldown frames; maintains higher frequency during cooldown. |
| `max_inc_damped` | float | 0.045 | Maximum PID output in damped state. |
| `max_inc_normal` | float | 0.075 | Maximum PID output in normal state. |
| `damped_perf_cap` | float | 0.92 | Perf ceiling in damped state. |
| `app_switch_gap_ms` | float | 3000.0 | App switch detection interval (ms). Frame gaps exceeding this are treated as app switches. |
| `app_switch_resume_perf` | float | 0.60 | Recovery perf after an app switch. |
| `freq_force_reapply_interval` | int | 30 | Interval in frames for reevaluating the range without hysteresis. Set to 0 to disable. |
| `verify_freq_interval_secs` | int | 3 | Effective frequency range check interval in seconds. Set to 0 to disable. |
| `fixed_max_frame_ms` | float | 500.0 | Maximum frame interval (ms). Frames exceeding this are ignored. |
| `cold_boot_ms` | int | 3500 | Cold boot duration (ms). Uses perf_cold_boot during this period. |
| `per_app_profiles` | map | {} | Per-game configuration, supporting `target_fps` and `fps_margin`. |

-----

### ⚙️ Advanced Configuration (`config.yaml` Explained)

yumi uses a YAML-formatted configuration file, allowing for deep customization.

#### 1️⃣ Metadata (`meta`)

This section defines the basic behavior of the daemon.

```yaml
meta:
  loglevel: "INFO"
  language: "en"
```

| Field | Type | Description |
| :--- | :--- | :--- |
| `loglevel` | string | Log level detail. Options: `DEBUG`, `INFO`, `WARN`, `ERROR`. Supports runtime hot-update. |
| `language` | string | Daemon log language. Currently supports `en` (English) and `zh` (Chinese). Supports runtime hot-switch. |

#### 2️⃣ Function Toggles (`function`)

```yaml
function:
  CpuIdleScalingGovernor: false
  IOOptimization: true
```

| Function | Description |
| :--- | :--- |
| `CpuIdleScalingGovernor`| Whether to allow custom CPU Idle governors (see `CpuIdle` section). |
| `IOOptimization` | Enables I/O optimization, iterating over all block devices to apply scheduler and parameter settings (see `IO_Settings` section). |

#### 3️⃣ I/O Settings (`IO_Settings`)

Requires `function.IOOptimization` to be `true`. When enabled, iterates over all block devices under `/sys/block/*` and applies the following parameters.

```yaml
IO_Settings:
  Scheduler: "none"
  read_ahead_kb: "128"
  nomerges: "2"
  iostats: "0"
```

| Field | Type | Description |
| :--- | :--- | :--- |
| `Scheduler` | string | I/O scheduler, e.g., `"none"`, `"mq-deadline"`, `"bfq"`, `"kyber"`. Leave empty to keep the system default. |
| `read_ahead_kb` | string | Read-ahead size (KB). |
| `nomerges` | string | Merge policy. `0` = allow merges, `1` = simple merges only, `2` = disable merges. |
| `iostats` | string | I/O statistics. `0` = disable (recommended, reduces overhead), `1` = enable. |

#### 4️⃣ CPU Idle (`CpuIdle`)

Requires `function.CpuIdleScalingGovernor` to be `true`.

```yaml
CpuIdle:
  current_governor: "ladder"
```

  * `current_governor`: Sets the CPU Idle governor.

#### 5️⃣ Performance Mode Configuration

Each performance mode can independently configure CPU Load Governor (CLG) parameters:

```yaml
# Powersave — maximize battery life
powersave:
  cpu_load_governor:
    governor: system
    freq_range_steps_below: 2
    up_threshold: 0.85
    down_threshold: 0.60
    smoothing_up: 0.40
    smoothing_down: 0.50
    down_rate_limit_ticks: 2
    up_rate_limit_ticks: 2
    headroom_factor: 1.10
    headroom_ramp: 0.15
    perf_floor: 0.10
    perf_ceil: 0.70
    perf_init: 0.30
    up_jump_threshold: 0.35
    slow_up_scale: 0.02
    slow_down_scale: 0.5
    down_fast_threshold: 0.10
    down_fast_mult: 2.5

# Balance — daily use
balance:
  cpu_load_governor:
    governor: system
    freq_range_steps_below: 2
    up_threshold: 0.80
    down_threshold: 0.50
    smoothing_up: 0.60
    smoothing_down: 0.30
    down_rate_limit_ticks: 3
    up_rate_limit_ticks: 2
    headroom_factor: 1.25
    headroom_ramp: 0.15
    perf_floor: 0.15
    perf_ceil: 1.0
    perf_init: 0.50
    up_jump_threshold: 0.35
    slow_up_scale: 0.02
    slow_down_scale: 0.5
    down_fast_threshold: 0.10
    down_fast_mult: 2.5

# Performance — prioritize responsiveness
performance:
  cpu_load_governor:
    governor: system
    freq_range_steps_below: 2
    up_threshold: 0.65
    down_threshold: 0.40
    smoothing_up: 0.80
    smoothing_down: 0.20
    down_rate_limit_ticks: 5
    up_rate_limit_ticks: 2
    headroom_factor: 1.40
    headroom_ramp: 0.15
    perf_floor: 0.35
    perf_ceil: 1.0
    perf_init: 0.60
    up_jump_threshold: 0.35
    slow_up_scale: 0.02
    slow_down_scale: 0.5
    down_fast_threshold: 0.10
    down_fast_mult: 2.5

# Fast — maximum performance
fast:
  cpu_load_governor:
    governor: system
    freq_range_steps_below: 2
    up_threshold: 0.01
    down_threshold: 0.01
    smoothing_up: 1.0
    smoothing_down: 0.01
    down_rate_limit_ticks: 10
    up_rate_limit_ticks: 2
    headroom_factor: 2.0
    headroom_ramp: 0.15
    perf_floor: 1.0
    perf_ceil: 1.0
    perf_init: 1.0
    up_jump_threshold: 0.35
    slow_up_scale: 0.02
    slow_down_scale: 0.5
    down_fast_threshold: 0.10
    down_fast_mult: 2.5
```

| Parameter | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `up_threshold` | float | 0.80 | Target perf gains headroom margin when load exceeds this threshold (headroom ramps smoothly near the threshold). |
| `down_threshold` | float | 0.50 | Ramps down at normal rate when load drops below this threshold; slow ramp-down inside the hysteresis band to avoid high-freq lockup. |
| `smoothing_up` | float | 0.60 | Ramp-up smoothing coefficient (larger = faster). |
| `smoothing_down` | float | 0.30 | Ramp-down smoothing coefficient (larger = faster). |
| `down_rate_limit_ticks` | int | 3 | Ramp-down rate limit (in ticks, each tick = 200ms). |
| `up_rate_limit_ticks` | int | 2 | Ramp-up rate limit (in ticks). Boost only after N consecutive high-load ticks to prevent transient spikes. |
| `headroom_factor` | float | 1.25 | Target perf = actual load × headroom, providing frequency margin; headroom transitions linearly near up_threshold to avoid step oscillation. |
| `headroom_ramp` | float | 0.15 | Headroom transition width: as load rises from up_threshold - headroom_ramp to up_threshold, headroom ramps linearly from 1.0 to headroom_factor. |
| `freq_range_steps_below` | int | 2 | Maximum steps below the target frequency. Set to 0 to use only the target frequency. |
| `perf_floor` | float | 0.15 | Performance floor. |
| `perf_ceil` | float | 1.0 | Performance ceiling. |
| `perf_init` | float | 0.50 | Initial performance value. |
| `up_jump_threshold` | float | 0.35 | When target perf exceeds current perf by more than this amount, ramp up via the fast path. |
| `slow_up_scale` | float | 0.02 | Minimum ramp-up rate basis inside the hysteresis band (scaling of smoothing_up); the rate ramps linearly toward full speed as util approaches up_threshold, preventing slow mid-load ramp-up. |
| `slow_down_scale` | float | 0.5 | Scaling factor applied to smoothing_down inside the hysteresis band (down_threshold..up_threshold), preventing high-freq lockup and hunting. |
| `down_fast_threshold` | float | 0.10 | Fast ramp-down triggers when load drops below this value (also bypasses the ramp-down confirmation delay). |
| `down_fast_mult` | float | 2.5 | Multiplier applied to smoothing_down for fast ramp-down. |
| `spike_jump_threshold` | float | 0.35 | Spike suppression: when load jumps more than this in a single tick, the increment is scaled by spike_decay, preventing isolated transient spikes (e.g. single core 0↔100%) from saturating perf instantly. |
| `spike_decay` | float | 0.30 | Fraction of the spike increment that is kept (0 = fully suppressed, 1 = no suppression). |

-----

### 📊 eBPF Probes — In Depth

yumi uses two eBPF probes for kernel-level data collection:

#### CPU Probe (`yumi-ebpf`)

Attached to `tracepoint/sched/sched_switch`, triggered on every context switch, recording:

  * **Per-core idle/busy time**: Accumulated via `PERCPU_ARRAY`; userspace reads and computes real utilization.
  * **Per-core current TID**: Used by userspace to compensate in real time for tasks that haven't yet triggered a sched_switch.
  * **Thread runtime**: Records cumulative CPU time in an `LRU_HASH` map to compute the foreground app's heaviest thread utilization, re-establishing a baseline after counter eviction/reset.

#### FPS Probe (`yumi-ebpf`)

Attached to a `libgui.so` frame submission function (uprobe), triggered on every frame submission. The `Surface::queueBuffer` symbol changed shape in Android 16 ROM backports and again in Android 17, so candidates are tried in order: the raw-pointer overload for Android 16 and below, the Android 16 interim `sp<GraphicBuffer>&&` overload, the Android 17 `sp<GraphicBuffer>`/`sp<Fence>` overloads, and finally the signature-stable `ANativeWindow` entry `hook_queueBuffer`:

  * **Kernel-side timestamp capture**: Records frame submission time via `bpf_ktime_get_ns()` and sends it through RingBuf, with a separate PerfEventArray fallback when RingBuf creation is unsupported. CPU, RingBuf FPS and PerfEvent FPS probes are compiled separately so their map failures are isolated. Device kernel features and permissions still determine availability.
  * **Per-PID uprobe attachment**: Each target process holds an independent eBPF instance. On PID switch, the old instance is automatically detached and a new one attached to the new PID, ensuring only the target process's frame events are captured.
  * **Userspace frame interval calculation**: Merges events by kernel timestamp, emits each new interval once, and filters abnormal intervals (1ms–200ms). It never replays a cached interval while rendering is stopped.
  * **Monitor failure handling**: CLG takes control only after valid CPU samples arrive; FAS also requires frames from the target process. Monitor exit or a two-second sample timeout releases the affected controller and attempts to restore the previous governor and frequency limits. Controller handovers first restore the previous governor and frequency limits.

-----

## 📥 Installation Instructions

### Prerequisites

1.  **Obtain Root Access**
2.  **Ensure kernel supports eBPF** (most Android 10+ devices already support this)

### Installation Steps

1.  **Download the Module** — Download the latest release from the [Releases](https://github.com/imacte/yumi/releases) page.
2.  **Flash the Module** — Flash the yumi module via Magisk / KernelSU.
3.  **Access the WebUI** — Once the module starts, open the WebUI in your browser to manage and configure settings.
4.  **Configure Rules** — Set performance strategies for different apps as needed.

## 🚀 Performance Optimization Suggestions

### Daily Use

1.  **Use Balance Mode** — CLG adaptive frequency scaling provides the best performance/power balance for most apps.
2.  **Set App Rules** — Assign FAS mode for gaming apps.

### Gaming Optimization

1.  **Use FAS Mode** — Frame-aware scheduling automatically saves power while maintaining smoothness; recommended as the primary gaming mode.
2.  **Configure Per-App Parameters** — Set `target_fps` and `fps_margin` for specific games in `rules.yaml`.
3.  **Tune PID Coefficients** — If frequency response feels too fast or too slow, fine-tune `kp`/`ki`/`kd`.
4.  **Monitor Temperature** — Set `core_temp_threshold` to enable thermal protection during extended gaming sessions.

### Power Saving Optimization

1.  **Use Powersave Mode** — CLG with low performance ceiling maximizes battery life in low-load scenarios.
2.  **Auto Screen-Off Savings** — No manual action needed; Doze mode activates automatically when the screen is off.
3.  **Optimize I/O Scheduler** — Reduce power consumption from storage access.

## 🔍 Troubleshooting

### Frequently Asked Questions

**Q: The module can't get Root access?**

  * Ensure your device is properly rooted and Magisk / KernelSU is installed.
  * Check your Root manager settings to ensure the yumi Root request has been granted.
  * Try reflashing the module or restarting the device.

**Q: eBPF probes fail to load?**

  * Ensure kernel supports eBPF (`CONFIG_BPF=y`, `CONFIG_BPF_SYSCALL=y`).
  * Check the logs for eBPF error messages.
  * Some older kernels may not support the required BPF features.

**Q: Smart Dynamic Mode isn't working?**

  * Verify that app rules are configured correctly.
  * Verify that the yumi module is installed and running correctly.
  * Check whether `ignored_apps` list accidentally excludes the target app.

**Q: Performance modes aren't switching?**

  * Verify that the yumi module is installed and running correctly.
  * View the yumi module logs to identify specific error messages.
  * Verify the configuration file format is correct (YAML syntax sensitive).

**Q: Frame rate is unstable in FAS mode?**

  * Check that `fps_gears` in `rules.yaml` includes the target frame rate.
  * Increasing `fps_margin` provides more headroom and reduces boundary fluctuations.
  * At DEBUG level, check the FAS heartbeat entries, logged at most once per second while FAS is active.
  * If the frequency is being overridden by thermal throttling, a "freq mismatch" message will appear in the logs — this is normal verification and recovery behavior.
  * Try configuring dedicated parameters for the game in `per_app_profiles`.

**Q: CPU utilization data seems inaccurate?**

  * The eBPF CPU probe requires kernel support for `tracepoint/sched/sched_switch`.
  * Userspace read cycle is 200ms, with real-time state compensation to improve accuracy.
  * Check the cpu_monitor initialization info in the logs to confirm the online core list is correct.

## 📊 Project Statistics

<div align="center">

[![Star History Chart](https://api.star-history.com/svg?repos=imacte/yumi&type=Date)](https://star-history.com/#imacte/yumi&Date)

</div>

## 📮 Contact Us

  * **GitHub Issues** — [For project issues and suggestions](https://github.com/imacte/yumi/issues)
  * **QQ Group** — 1036909137
  * **Telegram** — [Join TG Channel](https://t.me/+gp4adLJAsXYzMjc1)

-----

<div align="center">

<sub>📅 Document Updated: March 11, 2026</sub><br>
<sub>🚀 yumi — Giving every Android device the best performance experience</sub>

</div>
