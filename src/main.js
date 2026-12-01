import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { open } from '@tauri-apps/plugin-dialog';

const state = {
  media_kind: 'builtin',
  builtin_theme: 'glacier',
  media_path: null,
  fps: 24,
  brightness: 88,
  pushing: true,
  swap_rb: false,
  show_cpu_temp: true,
  show_cpu_usage: true,
  show_cpu_power: false,
  show_cpu_freq: false,
  show_gpu_temp: true,
  show_gpu_usage: false,
  show_gpu_power: false,
  show_gpu_freq: false,
  show_ram_usage: false,
  show_clock: true,
};

let lastTelemetry = {
  cpu_usage: 0,
  cpu_temp: null,
  cpu_power_w: null,
  cpu_freq_ghz: null,
  cpu_temp_note: null,
  gpu_temp: null,
  gpu_usage: null,
  gpu_power_w: null,
  gpu_freq_mhz: null,
  ram_usage: 0,
  clock: '--:--',
  date_str: '---',
};
let lastDevice = { connected: false, device_name: 'Vk-Copl-08', resolution: '480x480', error: null };
let syncTimer = null;
let syncSeq = 0;

// Elements
const syncStatus = document.getElementById('sync-status');
const syncText = document.getElementById('sync-text');
const devLed = document.getElementById('dev-led');
const devText = document.getElementById('dev-text');
const stageMeta = document.getElementById('stage-meta');
const cacheMeta = document.getElementById('cache-meta');

const lcdScreen = document.getElementById('lcd-screen');
const themeCanvas = document.getElementById('theme-canvas');
const previewCanvas = document.getElementById('preview-canvas');
const previewCtx = previewCanvas.getContext('2d', { alpha: false });
const previewImg = document.getElementById('preview-img');

const hudLayer = document.getElementById('hud-layer');
const hudCpu = document.getElementById('hud-cpu');
const hudCpuL1 = document.getElementById('hud-cpu-l1');
const hudCpuL2 = document.getElementById('hud-cpu-l2');
const hudGpu = document.getElementById('hud-gpu');
const hudGpuL1 = document.getElementById('hud-gpu-l1');
const hudGpuL2 = document.getElementById('hud-gpu-l2');
const hudCenter = document.getElementById('hud-center');
const hudCenterClock = document.getElementById('hud-center-clock');
const hudCenterDate = document.getElementById('hud-center-date');
const hudBottom = document.getElementById('hud-bottom');
const hudBottomClock = document.getElementById('hud-bottom-clock');
const hudBottomRam = document.getElementById('hud-bottom-ram');

const brightnessRange = document.getElementById('brightness-range');
const brightnessVal = document.getElementById('brightness-val');
const pushToggle = document.getElementById('push-toggle');
const pushStateLabel = document.getElementById('push-state-label');

const dropzone = document.getElementById('dropzone');
const kindChip = document.getElementById('kind-chip');
const fileLabel = document.getElementById('file-label');
const adminBtn = document.getElementById('admin-btn');

const valClock = document.getElementById('val-clock');
const valCpuUsage = document.getElementById('val-cpu-usage');
const valCpuTemp = document.getElementById('val-cpu-temp');
const valCpuPower = document.getElementById('val-cpu-power');
const valCpuFreq = document.getElementById('val-cpu-freq');
const valGpuTemp = document.getElementById('val-gpu-temp');
const valGpuUsage = document.getElementById('val-gpu-usage');
const valGpuPower = document.getElementById('val-gpu-power');
const valGpuFreq = document.getElementById('val-gpu-freq');
const valRamUsage = document.getElementById('val-ram-usage');

const swClock = document.getElementById('sw-clock');
const swCpuUsage = document.getElementById('sw-cpu-usage');
const swCpuTemp = document.getElementById('sw-cpu-temp');
const swCpuPower = document.getElementById('sw-cpu-power');
const swCpuFreq = document.getElementById('sw-cpu-freq');
const swGpuTemp = document.getElementById('sw-gpu-temp');
const swGpuUsage = document.getElementById('sw-gpu-usage');
const swGpuPower = document.getElementById('sw-gpu-power');
const swGpuFreq = document.getElementById('sw-gpu-freq');
const swRamUsage = document.getElementById('sw-ram-usage');
const swSwapRb = document.getElementById('sw-swap-rb');

function detectKindByExt(path) {
  const ext = (path.split('.').pop() || '').toLowerCase();
  if (ext === 'gif') return 'gif';
  if (['png', 'jpg', 'jpeg', 'webp', 'bmp'].includes(ext)) return 'image';
  return 'video';
}

function setSyncState(mode, msg) {
  syncStatus.className = `sync-status ${mode}`;
  syncText.textContent = msg;
}

let currentUiScale = 1;

function updateViewportScale() {
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  // Default window (960x640) stays 1.0x; maximized 1080p/2K/4K smoothly scales up with vector sharpness
  const target = Math.min(vw / 1160, vh / 700);
  const scale = target > 1.05 ? Math.min(3.2, Math.round(target * 100) / 100) : 1;
  if (scale !== currentUiScale) {
    currentUiScale = scale;
    document.documentElement.style.setProperty('--ui-scale', String(scale));
  }
  if (state.media_kind === 'builtin') {
    drawBuiltinThemeCanvas(state.builtin_theme);
  }
}

/**
 * Draw crisp procedural builtin theme once onto HiDPI 2D canvas (zero idle rAF loop).
 */
function drawBuiltinThemeCanvas(theme) {
  const dpr = (window.devicePixelRatio || 1) * currentUiScale;
  const size = Math.round((themeCanvas.clientWidth || 330) * dpr);
  if (themeCanvas.width !== size || themeCanvas.height !== size) {
    themeCanvas.width = size;
    themeCanvas.height = size;
  }
  const ctx = themeCanvas.getContext('2d');
  if (!ctx) return;

  const cx = size / 2;
  const cy = size / 2;

  if (theme === 'glacier') {
    const grad = ctx.createLinearGradient(0, 0, size, size);
    grad.addColorStop(0, '#f7fbff');
    grad.addColorStop(1, '#dcebf8');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, size, size);

    const glow = ctx.createRadialGradient(cx, size * 0.4, 0, cx, size * 0.4, size * 0.52);
    glow.addColorStop(0, 'rgba(14, 165, 233, 0.08)');
    glow.addColorStop(1, 'rgba(14, 165, 233, 0)');
    ctx.fillStyle = glow;
    ctx.fillRect(0, 0, size, size);

    ctx.strokeStyle = 'rgba(14, 165, 233, 0.22)';
    ctx.lineWidth = Math.max(1, size * 0.004);
    ctx.beginPath();
    ctx.arc(cx, cy, size * 0.41, 0, Math.PI * 2);
    ctx.stroke();

    for (let i = 0; i < 60; i++) {
      const a = (i / 60) * Math.PI * 2 - Math.PI / 2;
      const major = i % 5 === 0;
      const r0 = size * (major ? 0.378 : 0.388);
      const r1 = size * 0.4;
      ctx.strokeStyle = major ? 'rgba(14, 116, 184, 0.42)' : 'rgba(14, 116, 184, 0.18)';
      ctx.lineWidth = Math.max(1, size * (major ? 0.005 : 0.0025));
      ctx.beginPath();
      ctx.moveTo(cx + Math.cos(a) * r0, cy + Math.sin(a) * r0);
      ctx.lineTo(cx + Math.cos(a) * r1, cy + Math.sin(a) * r1);
      ctx.stroke();
    }
  } else if (theme === 'aurora') {
    ctx.fillStyle = '#0a1222';
    ctx.fillRect(0, 0, size, size);

    const g1 = ctx.createRadialGradient(size * 0.28, size * 0.42, 0, size * 0.28, size * 0.42, size * 0.55);
    g1.addColorStop(0, 'rgba(20, 184, 166, 0.65)');
    g1.addColorStop(1, 'rgba(20, 184, 166, 0)');
    ctx.fillStyle = g1;
    ctx.fillRect(0, 0, size, size);

    const g2 = ctx.createRadialGradient(size * 0.72, size * 0.62, 0, size * 0.72, size * 0.62, size * 0.55);
    g2.addColorStop(0, 'rgba(129, 140, 248, 0.58)');
    g2.addColorStop(1, 'rgba(129, 140, 248, 0)');
    ctx.fillStyle = g2;
    ctx.fillRect(0, 0, size, size);
  } else {
    const bg = ctx.createRadialGradient(cx, cy, 0, cx, cy, size * 0.62);
    bg.addColorStop(0, '#1c2432');
    bg.addColorStop(1, '#0e121a');
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, size, size);

    ctx.strokeStyle = 'rgba(148, 163, 184, 0.16)';
    ctx.lineWidth = Math.max(1, size * 0.003);
    ctx.beginPath();
    ctx.arc(cx, cy, size * 0.425, 0, Math.PI * 2);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(cx, cy, size * 0.345, 0, Math.PI * 2);
    ctx.stroke();

    for (let i = 0; i < 60; i++) {
      const a = (i / 60) * Math.PI * 2 - Math.PI / 2;
      const major = i % 5 === 0;
      const r0 = size * (major ? 0.362 : 0.384);
      const r1 = size * 0.408;
      ctx.strokeStyle = major ? '#38bdf8' : 'rgba(100, 116, 139, 0.55)';
      ctx.lineWidth = Math.max(1, size * (major ? 0.0055 : 0.0025));
      ctx.beginPath();
      ctx.moveTo(cx + Math.cos(a) * r0, cy + Math.sin(a) * r0);
      ctx.lineTo(cx + Math.cos(a) * r1, cy + Math.sin(a) * r1);
      ctx.stroke();
    }
  }
}

let previewRafId = null;
let previewLastDrawMs = 0;
let previewActiveFps = 0;
let previewInFlight = false;
let lastCachedFrames = -1;

function stopVideoPreviewLoop() {
  if (previewRafId !== null) {
    cancelAnimationFrame(previewRafId);
    previewRafId = null;
  }
  previewActiveFps = 0;
}

async function fetchSinglePreviewFrame() {
  if (previewInFlight || state.media_kind === 'builtin' || state.media_kind === 'image') return;
  previewInFlight = true;
  try {
    const buf = await invoke('get_preview_frame');
    if (buf && buf.byteLength === 240 * 240 * 4 && previewCtx) {
      const imgData = new ImageData(new Uint8ClampedArray(buf), 240, 240);
      previewCtx.putImageData(imgData, 0, 0);
    }
  } catch (_) {
  } finally {
    previewInFlight = false;
  }
}

function previewRafTick(now) {
  previewRafId = null;
  const targetFps = Math.max(1, Math.min(60, state.fps || 0));
  const intervalMs = 1000 / targetFps;
  if (now - previewLastDrawMs >= intervalMs - 1.5) {
    previewLastDrawMs = now;
    fetchSinglePreviewFrame();
  }
  if (previewActiveFps > 0) {
    previewRafId = requestAnimationFrame(previewRafTick);
  }
}

function syncPreviewLoopState() {
  const needsAnimated =
    (state.media_kind === 'video' || state.media_kind === 'gif') &&
    state.media_path &&
    state.pushing &&
    state.fps > 0;
  const activeWindow = document.visibilityState === 'visible' && document.hasFocus();

  if (needsAnimated && activeWindow) {
    const targetFps = Math.max(1, Math.min(60, state.fps));
    if (previewActiveFps !== targetFps || previewRafId === null) {
      stopVideoPreviewLoop();
      previewActiveFps = targetFps;
      previewLastDrawMs = 0;
      previewRafId = requestAnimationFrame(previewRafTick);
    }
  } else {
    stopVideoPreviewLoop();
  }
}

function updatePreviewMedia() {
  lcdScreen.style.filter = `brightness(${Math.max(20, state.brightness)}%)`;

  if (state.media_kind === 'builtin' || !state.media_path) {
    stopVideoPreviewLoop();
    previewImg.style.display = 'none';
    previewCanvas.style.display = 'none';
    themeCanvas.style.display = 'block';
    drawBuiltinThemeCanvas(state.builtin_theme);
    return;
  }

  themeCanvas.style.display = 'none';

  if (state.media_kind === 'video' || state.media_kind === 'gif') {
    previewImg.style.display = 'none';
    previewCanvas.style.display = 'block';
    fetchSinglePreviewFrame();
    syncPreviewLoopState();
  } else {
    stopVideoPreviewLoop();
    previewCanvas.style.display = 'none';
    previewImg.style.display = 'block';
    const src = convertFileSrc(state.media_path);
    if (previewImg.src !== src) previewImg.src = src;
  }
}

function setLiveVal(el, text, ok) {
  el.textContent = text;
  el.className = ok ? 'live-val' : 'live-val muted';
}

function renderTelemetry(t) {
  lastTelemetry = t;
  valClock.textContent = t.clock || '--:--';
  valCpuUsage.textContent = `${t.cpu_usage}%`;
  valRamUsage.textContent = `${t.ram_usage ?? 0}%`;

  if (t.cpu_temp != null) {
    setLiveVal(valCpuTemp, `${t.cpu_temp}°C`, true);
    adminBtn.style.display = 'none';
  } else {
    setLiveVal(valCpuTemp, '--°C', false);
    if (t.cpu_temp_action === 'install_pawnio') {
      adminBtn.textContent = '装驱动';
      adminBtn.title = '一键安装内置的微软签名 PawnIO 驱动以直读 CPU 温度与功耗';
      adminBtn.dataset.action = 'install_pawnio';
      adminBtn.style.display = 'inline-block';
    } else if (t.cpu_temp_action === 'relaunch_admin') {
      adminBtn.textContent = '提权';
      adminBtn.title = '以管理员身份重启以读取 CPU 温度与功耗传感器';
      adminBtn.dataset.action = 'relaunch_admin';
      adminBtn.style.display = 'inline-block';
    } else {
      adminBtn.style.display = 'none';
    }
  }

  setLiveVal(valCpuPower, t.cpu_power_w != null ? `${t.cpu_power_w}W` : '--W', t.cpu_power_w != null);
  setLiveVal(valCpuFreq, t.cpu_freq_ghz != null ? `${t.cpu_freq_ghz.toFixed(2)}G` : '--G', t.cpu_freq_ghz != null);
  setLiveVal(valGpuTemp, t.gpu_temp != null ? `${t.gpu_temp}°C` : '--°C', t.gpu_temp != null);
  setLiveVal(valGpuUsage, t.gpu_usage != null ? `${t.gpu_usage}%` : '--%', t.gpu_usage != null);
  setLiveVal(valGpuPower, t.gpu_power_w != null ? `${t.gpu_power_w}W` : '--W', t.gpu_power_w != null);
  setLiveVal(valGpuFreq, t.gpu_freq_mhz != null ? `${t.gpu_freq_mhz}M` : '--M', t.gpu_freq_mhz != null);

  // Match HUD theme & layout 1:1 with Rust compositor
  const isLightHud = state.media_kind === 'builtin' && state.builtin_theme === 'glacier';
  hudLayer.className = `hud-layer ${isLightHud ? 'light-hud' : 'dark-hud'}`;

  const cpuL1 = [];
  if (state.show_cpu_temp) cpuL1.push(t.cpu_temp != null ? `${t.cpu_temp}°C` : '--°C');
  if (state.show_cpu_usage) cpuL1.push(`${t.cpu_usage}%`);
  const cpuL2 = [];
  if (state.show_cpu_power) cpuL2.push(t.cpu_power_w != null ? `${t.cpu_power_w}W` : '--W');
  if (state.show_cpu_freq) cpuL2.push(t.cpu_freq_ghz != null ? `${t.cpu_freq_ghz.toFixed(2)}G` : '--G');

  if (cpuL1.length && cpuL2.length) {
    hudCpu.style.display = 'flex';
    hudCpuL1.textContent = `CPU ${cpuL1.join(' · ')}`;
    hudCpuL2.textContent = cpuL2.join(' · ');
    hudCpuL2.style.display = 'block';
  } else if (cpuL1.length || cpuL2.length) {
    hudCpu.style.display = 'flex';
    hudCpuL1.textContent = `CPU ${(cpuL1.length ? cpuL1 : cpuL2).join(' · ')}`;
    hudCpuL2.style.display = 'none';
  } else {
    hudCpu.style.display = 'none';
  }

  const gpuL1 = [];
  if (state.show_gpu_temp) gpuL1.push(t.gpu_temp != null ? `${t.gpu_temp}°C` : '--°C');
  if (state.show_gpu_usage) gpuL1.push(t.gpu_usage != null ? `${t.gpu_usage}%` : '--%');
  const gpuL2 = [];
  if (state.show_gpu_power) gpuL2.push(t.gpu_power_w != null ? `${t.gpu_power_w}W` : '--W');
  if (state.show_gpu_freq) gpuL2.push(t.gpu_freq_mhz != null ? `${t.gpu_freq_mhz}M` : '--M');

  if (gpuL1.length && gpuL2.length) {
    hudGpu.style.display = 'flex';
    hudGpuL1.textContent = `GPU ${gpuL1.join(' · ')}`;
    hudGpuL2.textContent = gpuL2.join(' · ');
    hudGpuL2.style.display = 'block';
  } else if (gpuL1.length || gpuL2.length) {
    hudGpu.style.display = 'flex';
    hudGpuL1.textContent = `GPU ${(gpuL1.length ? gpuL1 : gpuL2).join(' · ')}`;
    hudGpuL2.style.display = 'none';
  } else {
    hudGpu.style.display = 'none';
  }

  const showBottomClock = state.show_clock && state.media_kind !== 'builtin';
  const showBottomRam = Boolean(state.show_ram_usage);

  if (state.show_clock && state.media_kind === 'builtin') {
    hudCenter.style.display = 'flex';
    hudCenterClock.textContent = t.clock || '--:--';
    hudCenterDate.textContent = t.date_str || '';
  } else {
    hudCenter.style.display = 'none';
  }

  if (showBottomClock || showBottomRam) {
    hudBottom.style.display = 'flex';
    hudBottomClock.style.display = showBottomClock ? 'block' : 'none';
    if (showBottomClock) hudBottomClock.textContent = t.clock || '--:--';
    hudBottomRam.style.display = showBottomRam ? 'block' : 'none';
    if (showBottomRam) hudBottomRam.textContent = `RAM ${t.ram_usage ?? 0}%`;
  } else {
    hudBottom.style.display = 'none';
  }
}

function renderDevice(dev) {
  lastDevice = dev;
  if (dev.connected) {
    devLed.className = 'dev-led on';
    devText.textContent = `${dev.device_name} 已连接`;
    const isStatic = state.fps === 0 || state.media_kind === 'builtin' || state.media_kind === 'image';
    stageMeta.textContent = !state.pushing ? '已暂停' : isStatic ? 'STATIC' : `${state.fps} FPS`;
  } else {
    devLed.className = 'dev-led off';
    devText.textContent = dev.error ? `未连接 (${dev.error})` : '未连接';
    stageMeta.textContent = 'OFFLINE';
  }
}

function syncUi() {
  brightnessRange.value = state.brightness;
  brightnessVal.textContent = `${state.brightness}%`;
  pushToggle.checked = state.pushing;
  pushStateLabel.textContent = state.pushing ? '推流中' : '已暂停';

  swClock.checked = state.show_clock;
  swCpuUsage.checked = state.show_cpu_usage;
  swCpuTemp.checked = state.show_cpu_temp;
  swCpuPower.checked = Boolean(state.show_cpu_power);
  swCpuFreq.checked = Boolean(state.show_cpu_freq);
  swGpuTemp.checked = state.show_gpu_temp;
  swGpuUsage.checked = state.show_gpu_usage;
  swGpuPower.checked = Boolean(state.show_gpu_power);
  swGpuFreq.checked = Boolean(state.show_gpu_freq);
  swRamUsage.checked = Boolean(state.show_ram_usage);
  swSwapRb.checked = state.swap_rb;

  document.querySelectorAll('#fps-seg .seg-btn').forEach((btn) => {
    btn.classList.toggle('active', Number(btn.dataset.fps) === state.fps);
  });

  document.querySelectorAll('#theme-grid .theme-btn').forEach((btn) => {
    btn.classList.toggle(
      'active',
      state.media_kind === 'builtin' && btn.dataset.theme === state.builtin_theme
    );
  });

  kindChip.textContent = state.media_kind.toUpperCase();
  if (state.media_kind === 'builtin' || !state.media_path) {
    fileLabel.textContent = '拖入或选择 MP4 / GIF / PNG / JPG';
  } else {
    const parts = state.media_path.split(/[/\\]/);
    fileLabel.textContent = parts[parts.length - 1] || state.media_path;
  }

  updatePreviewMedia();
  renderTelemetry(lastTelemetry);
  renderDevice(lastDevice);
}

/**
 * Push config to Rust backend with explicit in-flight state & debounce support.
 */
function scheduleApply(delayMs = 0, busyMsg = '同步中...') {
  if (syncTimer) clearTimeout(syncTimer);
  syncTimer = setTimeout(async () => {
    const mySeq = ++syncSeq;
    setSyncState('busy', busyMsg);
    try {
      const snap = await invoke('apply_config', { newConfig: { ...state } });
      if (mySeq !== syncSeq) return;
      Object.assign(state, snap.config);
      lastCachedFrames = snap.cached_frames;
      cacheMeta.textContent = `缓存 ${snap.cached_frames} 帧`;
      renderTelemetry(snap.telemetry);
      renderDevice(snap.device);
      if (state.media_kind === 'video' || state.media_kind === 'gif') {
        fetchSinglePreviewFrame();
        syncPreviewLoopState();
      }
      setSyncState('', '已同步');
    } catch (err) {
      if (mySeq !== syncSeq) return;
      setSyncState('error', `失败: ${err}`);
    }
  }, delayMs);
}

function selectLocalFile(path) {
  state.media_path = path;
  state.media_kind = detectKindByExt(path);
  syncUi();
  const msg = state.media_kind === 'video' ? '正在解码视频帧...' : '正在加载媒体...';
  scheduleApply(0, msg);
}

// Theme buttons
document.querySelectorAll('#theme-grid .theme-btn').forEach((btn) => {
  btn.addEventListener('click', () => {
    state.media_kind = 'builtin';
    state.media_path = null;
    state.builtin_theme = btn.dataset.theme;
    syncUi();
    scheduleApply(0, '切换主题中...');
  });
});

// FPS pills
document.querySelectorAll('#fps-seg .seg-btn').forEach((btn) => {
  btn.addEventListener('click', () => {
    state.fps = Number(btn.dataset.fps);
    syncUi();
    const msg = state.media_kind === 'video' ? '正在重新采样帧率...' : '同步中...';
    scheduleApply(0, msg);
  });
});

// Brightness slider (instant preview + 120ms debounced USB push)
brightnessRange.addEventListener('input', () => {
  state.brightness = Number(brightnessRange.value);
  brightnessVal.textContent = `${state.brightness}%`;
  lcdScreen.style.filter = `brightness(${Math.max(20, state.brightness)}%)`;
  scheduleApply(120, '同步亮度...');
});

// Push live toggle
pushToggle.addEventListener('change', () => {
  state.pushing = pushToggle.checked;
  pushStateLabel.textContent = state.pushing ? '推流中' : '已暂停';
  renderDevice(lastDevice);
  syncPreviewLoopState();
  scheduleApply(0, state.pushing ? '恢复推流...' : '暂停推流...');
});

// Telemetry toggles (instant preview + instant push)
[
  [swClock, 'show_clock'],
  [swCpuUsage, 'show_cpu_usage'],
  [swCpuTemp, 'show_cpu_temp'],
  [swCpuPower, 'show_cpu_power'],
  [swCpuFreq, 'show_cpu_freq'],
  [swGpuTemp, 'show_gpu_temp'],
  [swGpuUsage, 'show_gpu_usage'],
  [swGpuPower, 'show_gpu_power'],
  [swGpuFreq, 'show_gpu_freq'],
  [swRamUsage, 'show_ram_usage'],
  [swSwapRb, 'swap_rb'],
].forEach(([el, key]) => {
  el.addEventListener('change', () => {
    state[key] = el.checked;
    renderTelemetry(lastTelemetry);
    scheduleApply(0, '同步叠加项...');
  });
});

// File picker
dropzone.addEventListener('click', async () => {
  const selected = await open({
    multiple: false,
    filters: [
      {
        name: 'Media (Video / GIF / Image)',
        extensions: ['mp4', 'mov', 'mkv', 'webm', 'avi', 'gif', 'png', 'jpg', 'jpeg', 'webp', 'bmp'],
      },
    ],
  });
  if (typeof selected === 'string') {
    selectLocalFile(selected);
  }
});

// Install PawnIO driver or elevate to read CPU Temp
adminBtn.addEventListener('click', async () => {
  const action = adminBtn.dataset.action || 'relaunch_admin';
  if (action === 'install_pawnio') {
    setSyncState('busy', '正在启动内置 PawnIO 驱动安装...');
    try {
      await invoke('install_pawnio');
      setSyncState('', '安装完成后温度将自动显示');
    } catch (err) {
      setSyncState('error', `${err}`);
    }
  } else {
    setSyncState('busy', '请求管理员授权...');
    try {
      await invoke('relaunch_admin');
    } catch (err) {
      setSyncState('error', `${err}`);
    }
  }
});

// Native Tauri drag-and-drop
try {
  const appWin = getCurrentWebviewWindow();
  appWin.onDragDropEvent((event) => {
    if (event.payload.type === 'enter' || event.payload.type === 'over') {
      dropzone.classList.add('dragover');
    } else if (event.payload.type === 'leave') {
      dropzone.classList.remove('dragover');
    } else if (event.payload.type === 'drop') {
      dropzone.classList.remove('dragover');
      const paths = event.payload.paths;
      if (paths && paths.length > 0) {
        selectLocalFile(paths[0]);
      }
    }
  });
} catch (_) {}

// Redraw builtin canvas crisply on resize & smoothly scale maximized/4K viewports
window.addEventListener('resize', updateViewportScale);
window.addEventListener('focus', syncPreviewLoopState);
window.addEventListener('blur', syncPreviewLoopState);
document.addEventListener('visibilitychange', syncPreviewLoopState);
new ResizeObserver(() => {
  if (state.media_kind === 'builtin') {
    drawBuiltinThemeCanvas(state.builtin_theme);
  }
}).observe(themeCanvas);
updateViewportScale();

async function poll() {
  try {
    const snap = await invoke('get_state');
    const framesChanged = snap.cached_frames !== lastCachedFrames;
    lastCachedFrames = snap.cached_frames;
    cacheMeta.textContent = `缓存 ${snap.cached_frames} 帧`;
    renderTelemetry(snap.telemetry);
    renderDevice(snap.device);
    if (framesChanged && (state.media_kind === 'video' || state.media_kind === 'gif')) {
      fetchSinglePreviewFrame();
    }
  } catch (_) {}
}

(async () => {
  try {
    const snap = await invoke('get_state');
    Object.assign(state, snap.config);
    cacheMeta.textContent = `缓存 ${snap.cached_frames} 帧`;
    lastTelemetry = snap.telemetry;
    lastDevice = snap.device;
    syncUi();
  } catch (_) {
    syncUi();
  }
  setInterval(poll, 1000);
})();
