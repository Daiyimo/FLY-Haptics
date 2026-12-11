import { setupTester } from './tester.js';

const $ = id => document.getElementById(id);
const pages = { overview: '触觉调节', games: '游戏配置', dualsense: 'DS 兼容', 'preset-manager': '预设管理', tester: '手柄测试', settings: '驱动与设置' };
const aliases = { workspace: 'overview', tuning: 'overview', preview: 'overview', presets: 'preset-manager', 'gamepad-test': 'tester', 'ds-test': 'tester', drivers: 'settings' };
const workspacePages = ['overview', 'dualsense', 'games'];
const modeNames = { audio: '游戏音频', dualsense: 'DS 兼容（XDS）', native: 'X-Haptics 原生', udp: '赛车遥测', off: '关闭' };
const isTestGameID = id => /^local\.fly-haptics-ds-test-[0-9a-f]{8}$/i.test(id);
const isTestGame = game => isTestGameID(game.gameId) || game.executables?.some(name => name.toLowerCase() === 'fly-haptics-ds-test.exe');
const phases = { waitingDevice: '等待手柄', preparing: '准备中', recovering: '恢复设备中', fault: '运行异常', active: '运行中', disabled: '已暂停', stopping: '正在停止', waiting: '等待数据' };
const channels = [
  ['LG', '左握把', 'gripLeftEnabled', 'gripOutputGainDb'], ['RG', '右握把', 'gripRightEnabled', 'gripOutputGainDb'],
  ['LT', '左扳机', 'triggerLeftEnabled', 'triggerOutputGainDb'], ['RT', '右扳机', 'triggerRightEnabled', 'triggerOutputGainDb'],
];
const presets = [
  ['均衡默认', '平衡力度与细节', 'hpss-balanced', 'hpss-punch', 'texture-balanced', .4],
  ['柔和手感', '减轻持续震动', 'hpss-rounded', 'hpss-sensitive', 'texture-soft', .25],
  ['冲击增强', '突出爆炸和碰撞', 'hpss-sharp', 'hpss-punch', 'texture-high', .68],
];
let page = 'overview', app = {}, link = {}, info = {}, managed = [], profile = null, defaultProfile = null, profileOptions = {};
let refreshing = false, mutating = false, editingGame = null, editingMode = null, importTarget = '', noticeTimer, browseVersion = 0;
let dsTesting = false, dsGameID = '', dsTest = {};
let offlinePreview = false, previewBackup = null;

function create(tag, className = '', value = '') {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (value) element.textContent = value;
  return element;
}
function icon(id) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const use = document.createElementNS(svg.namespaceURI, 'use');
  use.setAttribute('href', `#i-${id}`);
  svg.setAttribute('aria-hidden', 'true');
  svg.append(use);
  return svg;
}
function button(label, run) {
  const result = create('button', 'button', label);
  result.type = 'button';
  result.onclick = run;
  return result;
}
const get = (route, query = {}) => api(route + (Object.keys(query).length ? `?${new URLSearchParams(query)}` : ''));
const post = (route, body = {}, query = {}) => api(route + (Object.keys(query).length ? `?${new URLSearchParams(query)}` : ''), body);
async function api(route, body) {
  const options = { cache: 'no-store', signal: AbortSignal.timeout(body instanceof File ? 125000 : route === '/xds/install' ? 65000 : 8000) };
  if (body !== undefined) Object.assign(options, {
    method: 'POST', headers: { 'X-Fly-Haptics': '1', 'Content-Type': body instanceof File ? 'application/octet-stream' : 'application/json' },
    body: body instanceof File ? body : JSON.stringify(body),
  });
  const response = await fetch(`/api${route}`, options);
  const result = await response.json().catch(() => null);
  if (!response.ok || !result || result.ok === false) throw Error(result?.error || `请求失败（${response.status}）`);
  return result;
}
function notify(message, error = false) {
  const panel = $('notice');
  panel.textContent = message;
  panel.dataset.state = error ? 'error' : 'ready';
  panel.hidden = false;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => { panel.hidden = true; }, error ? 8500 : 3700);
}
async function act(action) {
  if (mutating) return;
  mutating = true;
  try { await action(); } catch (error) { notify(error.message, true); }
  finally { mutating = false; renderOverview(); renderDualSense(); }
}
const command = (method, data = {}) => post('/audio-link/command', { method, ...data });
const sessionCommand = (method, data = {}) => command(method, {
  expectedRevision: link.revision, gameSessionId: link.gameSessionId, gameId: link.gameId || 'system', ...data,
});

function buildOverview() {
  for (const [label, title, key] of channels) {
    const row = create('div', 'channel');
    const meter = create('meter');
    meter.id = `${key}-meter`;
    meter.min = -24; meter.max = 18; meter.value = -24;
    meter.setAttribute('aria-label', `${title}增益`);
    const value = create('output', '', '—'); value.id = `${key}-gain`;
    const toggle = create('button', 'switch'); toggle.id = key; toggle.disabled = true;
    toggle.setAttribute('role', 'switch'); toggle.setAttribute('aria-label', title);
    toggle.setAttribute('aria-checked', 'false');
    toggle.onclick = () => act(async () => {
      info.motors = (await post('/motors', { [key]: !info.motors?.[key] })).motors;
    });
    row.append(create('code', '', label), create('b', '', title), meter, value, toggle);
    $('channels').append(row);
  }
  for (const [index, [title, detail]] of presets.entries()) {
    const preset = create('button', 'preset');
    preset.id = `preset-${index}`;
    preset.setAttribute('aria-pressed', 'false');
    preset.disabled = true;
    const label = create('span'); label.append(create('strong', '', title), create('small', '', detail));
    preset.append(icon(index === 2 ? 'target' : 'wave'), label, create('span', '', '应用'));
    preset.onclick = () => act(() => applyPreset(index));
    $('presets').append(preset);
  }
  for (const [title, key] of [['握把增益', 'gripOutputGainDb'], ['扳机增益', 'triggerOutputGainDb']]) {
    const row = create('label', 'field gain-row', title);
    const input = create('input'); input.type = 'range'; input.min = -24; input.max = 18; input.step = 1;
    input.dataset.key = key; input.disabled = true;
    const current = create('output', '', '—');
    input.oninput = () => { current.value = `${input.value} dB`; };
    input.onchange = () => act(async () => {
      info.motors = (await post('/motors', { [key]: input.valueAsNumber })).motors;
      refreshGains();
    });
    row.append(input, current); $('gains').append(row);
  }
}

function deviceStatus() {
  const physical = link.physicalDevice || {};
  const hid = info.hid || {};
  if (app.phase === 'starting' || !app.phase) return ['正在检测', 'starting'];
  if (app.phase !== 'ready') return ['引擎未就绪', 'error'];
  if (app.noDevice) return ['设备访问已停用', 'offline'];
  if (!physical.connected && !hid.connected) return ['未连接', 'offline'];
  if (hid.officialRunning && !physical.ready) return ['设备被占用', 'error'];
  if (hid.connected && !hid.fcQueryDone) return ['验证固件中', 'starting'];
  if (hid.connected && !hid.fcSupported && !physical.ready) return [hid.fcQueryAnswered ? '固件不兼容' : '固件验证失败', 'error'];
  return physical.ready || hid.ready ? ['已连接', 'ready'] : ['准备中', 'starting'];
}

function sessionControl() {
  const backendReady = app.phase === 'ready' && Boolean(link.connected);
  const phase = link.runtime?.phase;
  const recovering = ['stopping', 'recovering'].includes(phase);
  const online = !app.noDevice && Boolean(link.physicalDevice?.connected || info.hid?.connected);
  const verified = !info.hid?.officialRunning && !['固件不兼容', '固件验证失败'].includes(deviceStatus()[0]);
  const enabled = Boolean(link.workEnabled);
  const mayStart = backendReady && online && verified && !recovering;
  const mayStop = backendReady && enabled && !recovering;
  return { backendReady, phase, recovering, online, enabled, mayStart, mayStop };
}

function renderOverview() {
  const backendReady = app.phase === 'ready';
  const [status, color] = deviceStatus();
  for (const id of ['device-chip', 'side-dot']) $(id).dataset.state = color;
  $('side-status').textContent = status;
  $('device-count').textContent = `${link.physicalDevice?.devices?.length || Number(Boolean(link.physicalDevice?.connected || info.hid?.connected))} 台`;
  $('device-chip').lastElementChild.textContent = status;
  $('device-hint').textContent = color === 'ready' ? (link.physicalDevice?.name || '设备已通过验证') : 'USB-C 有线 / 2.4 GHz 接收器';
  $('app-badge').dataset.state = app.phase || 'starting';
  $('app-badge').lastElementChild.textContent = ({ ready: '引擎在线', starting: '正在启动', missing: '缺少引擎', error: '引擎离线' })[app.phase] || '正在启动';
  const mode = link.runtime?.activeMode || link.selectedMode || 'audio';
  const session = sessionControl();
  $('output-mode').textContent = mode === 'audio' ? '左右握把与左右扳机' : modeNames[mode] || '等待模式';
  $('output-status').textContent = !session.backendReady ? '等待引擎' : !session.online ? '等待手柄' : !session.enabled ? '未启动' : phases[session.phase] || '等待数据';
  const action = $('session-action');
  action.dataset.running = String(session.mayStop);
  action.disabled = offlinePreview || mutating || !(session.mayStop || session.mayStart);
  action.lastElementChild.textContent = session.recovering ? '正在恢复设备' : session.mayStop ? '停止触觉反馈' : '启动触觉反馈';
  $('session-hint').textContent = !session.backendReady ? '等待引擎就绪。' : session.recovering ? '请保持手柄连接，等待设备恢复。' :
    !session.online ? (session.enabled ? '触觉已开启，等待手柄重连。' : '请连接手柄后启动。') : !session.mayStart && !session.mayStop ? status : session.enabled ?
      (session.phase === 'active' ? '触觉会话运行中。' : '触觉已开启，等待音频或游戏信号。') : '手柄已连接，可以启动。';
  $('preview-link').hidden = session.online || offlinePreview;
  const sourceName = mode === 'audio' ? (link.audioInput === 'enhanced' ? '增强音轨' : link.gameId && link.gameId !== 'system' ? '系统游戏音频' : '系统音频') : modeNames[mode];
  $('signal-source').textContent = page === 'dualsense' ? 'DS 兼容 · 左右握把波形' : sourceName || '系统音频';
  for (const [, , key, gain] of channels) {
    const motor = info.motors || {};
    $(key).disabled = offlinePreview || !backendReady || mode !== 'audio' || typeof motor[key] !== 'boolean' || mutating;
    $(key).setAttribute('aria-checked', motor[key] ? 'true' : 'false');
    $(`${key}-meter`).value = motor[key] ? motor[gain] ?? -24 : -24;
    $(`${key}-gain`).value = Number.isFinite(motor[gain]) ? `${motor[gain]} dB` : '—';
  }
  for (const [index, [, , grip, trigger, fusion, intensity]] of presets.entries()) {
    const tile = $(`preset-${index}`);
    const applied = defaultProfile?.grip?.mix?.grip?.profile === `grip_dsp/${grip}` && defaultProfile?.trigger?.mix?.trigger?.profile === `trigger_dsp/${trigger}` &&
      defaultProfile?.grip?.mix?.fusion?.profile === `fusion_dsp/${fusion}` && Math.abs(defaultProfile?.trigger?.mix?.trigger?.gain - intensity) < .001;
    tile.disabled = !backendReady || !defaultProfile || mutating;
    tile.setAttribute('aria-pressed', String(applied));
    tile.lastElementChild.textContent = applied ? '已选' : '应用';
  }
  const gamesCount = link.games?.filter(game => !isTestGame(game)).length || 0;
  $('nav-games').hidden = !gamesCount;
  $('nav-games').textContent = gamesCount || '';
  $('engine-message').textContent = app.message || '等待引擎';
  $('setting-engine').textContent = `${$('app-badge').lastElementChild.textContent}${link.version ? ' · ' + link.version : ''}`;
  $('diagnostic-device').textContent = link.physicalDevice?.error || link.physicalDevice?.name || status;
  $('data-dir').textContent = app.dataDir || '—';
  $('app-version').textContent = app.version || '—';
  $('app-address').textContent = location.host;
  $('system-audio').disabled = offlinePreview || !backendReady || !link.connected || mutating;
  $('system-audio').checked = Boolean(link.systemAudioEnabled);
  for (const id of ['import-game', 'add-game', 'driver-check']) $(id).disabled = !backendReady;
}

async function refresh() {
  if (refreshing || mutating) return;
  refreshing = true;
  try {
    const previousPhase = app.phase;
    app = await get('/app');
    if (app.phase === 'ready') {
      const [nextLink, nextInfo] = await Promise.all([get('/audio-link/state'), get('/info')]);
      if (!mutating) [link, info] = [nextLink, nextInfo];
      if (dsTesting && !mutating) dsTest = await get('/app/ds-test');
      if (previousPhase !== 'ready') {
        defaultProfile = (await get('/user/profile', { id: 'default' })).profile;
        await loadPage();
      }
      if (page === 'overview') refreshGains();
    } else { link = {}; info = {}; defaultProfile = null; }
  } catch (error) {
    app = { ...app, phase: 'error', message: error.message }; link = {}; info = {};
  } finally { refreshing = false; renderOverview(); renderDualSense(); }
}

async function saveProfile(id, draft) {
  await post('/user/profile', draft, { id, saveOnly: 1 });
  if (id === 'default') defaultProfile = draft;
  if ((link.fusionProfileId || 'default') === id) await post('/user/profile/apply', {}, { id, onlyIfCurrent: 1 });
}
async function applyPreset(index) {
  const [name, , grip, trigger, fusion, gain] = presets[index];
  const draft = (await get('/user/profile', { id: 'default' })).profile;
  draft.grip.mix.grip.profile = `grip_dsp/${grip}`;
  draft.trigger.mix.trigger.profile = `trigger_dsp/${trigger}`;
  draft.trigger.mix.trigger.gain = gain;
  draft.grip.mix.fusion.profile = `fusion_dsp/${fusion}`;
  await saveProfile('default', draft);
  notify(`全局方案已保存 · ${name}`);
}
const changeWork = () => act(async () => {
  [link, info] = await Promise.all([get('/audio-link/state'), get('/info')]);
  const control = sessionControl();
  const enabled = !control.enabled;
  if (offlinePreview || (enabled ? !control.mayStart : !control.mayStop)) {
    throw Error('请检查手柄连接和当前会话状态。');
  }
  if (enabled && link.systemAudioEnabled !== false) {
    const response = await get('/user/profile', { id: 'default' });
    if (response.profile.enabled === false) {
      // Older releases persisted the session switch in the default DSP profile.
      defaultProfile = { ...response.profile, enabled: true };
      await post('/user/profile', defaultProfile, { id: 'default', saveOnly: 1 });
      link = await get('/audio-link/state');
    }
  }
  await sessionCommand('SetWorkEnabled', { enabled });
  link = await get('/audio-link/state');
  notify(link.workEnabled ? '已开启触觉反馈' : '已停止触觉反馈');
});
$('session-action').onclick = changeWork;
$('refresh').onclick = async () => { await refresh(); notify(app.phase === 'ready' ? `检测完成 · ${deviceStatus()[0]}` : app.message, app.phase === 'error'); };

function navigate() {
  const target = location.hash.slice(1);
  setOfflinePreview(target === 'preview');
  dsTesting = target === 'ds-test';
  page = Object.hasOwn(aliases, target) ? aliases[target] : Object.hasOwn(pages, target) ? target : 'overview';
  for (const key of Object.keys(pages)) {
    $(key).hidden = key !== page;
  }
  const workspace = workspacePages.includes(page);
  $('workspace-modes').hidden = !workspace;
  const representativePage = workspace ? 'overview' : page;
  for (const link of document.querySelectorAll('[data-nav], [data-workspace]')) {
    const selected = link.dataset.nav === representativePage || link.dataset.workspace === page;
    if (selected) link.setAttribute('aria-current', 'page'); else link.removeAttribute('aria-current');
  }
  const title = dsTesting ? 'DS 兼容测试' : pages[page];
  $('current-page').textContent = title;
  document.title = `FLY-Haptics · ${title}`;
  $('ds-test-session').hidden = !dsTesting;
  for (const [id, current] of [['test-native-mode', !dsTesting], ['test-ds-mode', dsTesting]]) {
    if (current) $(id).setAttribute('aria-current', 'page'); else $(id).removeAttribute('aria-current');
  }
  setTesterMode(dsTesting);
  if (page === 'dualsense') $('ds-wave-host').append($('signal-panel'));
  else if ($('signal-panel').parentElement === $('ds-wave-host')) $('gain-panel').before($('signal-panel'));
  if (target === 'tuning' || offlinePreview) requestAnimationFrame(() => $('tuning-panel').scrollIntoView({ block: 'start' }));
  renderOverview();
  renderDualSense();
  void loadPage().catch(error => notify(error.message, true));
}

async function loadPage() {
  if (page === 'games') {
    if (app.phase === 'ready') await loadGames(); else renderGames();
  }
  if (page === 'settings') await loadDiagnostics();
  if (app.phase === 'ready' && (page === 'overview' || page === 'preset-manager')) {
    await loadTuning();
    if (page === 'preset-manager') await loadSavedPresets();
  }
  if ((dsTesting || page === 'dualsense') && app.phase === 'ready') {
    if (dsTesting) dsTest = await get('/app/ds-test');
    if (!driver.state) await checkDriver().catch(() => {});
    renderDualSense();
  }
}

async function loadGames() {
  managed = ((await command('GetManagedGames')).games || []).filter(game => !isTestGame(game));
  renderGames();
}
function renderGames() {
  const terms = $('game-search').value.trim().toLowerCase();
  const filtered = managed.filter(game => `${game.name} ${game.gameId} ${(game.executables || []).join(' ')}`.toLowerCase().includes(terms));
  $('game-count').textContent = `${filtered.length} 条配置`;
  $('game-list').replaceChildren();
  if (!filtered.length) {
    $('game-list').append(create('p', 'empty', app.phase === 'ready' ? (terms ? '未找到匹配的游戏。' : '可以新增游戏或导入 GPack。') : '启动 Fusion 引擎后可管理游戏配置。'));
    return;
  }
  for (const game of filtered) {
    const row = create('article', 'game-row');
    const title = create('div');
    title.append(create('h3', '', game.name), create('small', '', (game.executables || []).join(', ') || game.gameId));
    if (game.hasAdapter) title.append(create('small', '', `GPack · ${game.adapterVersion || '已安装'}`));
    const modes = create('select'); modes.setAttribute('aria-label', `${game.name}运行模式`);
    const selected = game.selectedMode || 'audio';
    for (const entry of game.modeCapabilities || []) {
      if (entry.available || entry.id === selected) modes.add(new Option(modeNames[entry.id] || entry.id, entry.id));
    }
    modes.value = selected;
    modes.onchange = () => act(async () => {
      const value = modes.value; modes.value = selected;
      if (value === 'dualsense' && !(await checkDriver()).ready) throw Error('USBip 驱动未就绪。请在「驱动与设置」中检查驱动。');
      await command('SetManagedGameOptions', { gameId: game.gameId, selectedMode: value });
      await loadGames(); notify('运行模式已保存');
    });
    const options = create('div');
    const audioOptions = game.modeOptions?.audio || {};
    if (selected === 'audio') {
      const source = create('select'); source.setAttribute('aria-label', `${game.name}音源`);
      source.add(new Option('系统游戏音频', 'system'));
      if (game.enhancedAvailable) for (const preset of game.profiles || []) source.add(new Option(`增强 · ${preset.name}`, `enhanced:${preset.id}`));
      const saved = audioOptions.input === 'enhanced' ? `enhanced:${audioOptions.mixProfileId || game.defaultMixProfileId || ''}` : 'system';
      if (![...source.options].some(option => option.value === saved)) {
        const missing = new Option('已选增强方案不可用', saved); missing.disabled = true; source.add(missing);
      }
      source.value = saved;
      source.onchange = () => act(async () => {
        const enhanced = source.value.startsWith('enhanced:');
        const data = { gameId: game.gameId, selectedMode: 'audio', audioInput: enhanced ? 'enhanced' : 'system' };
        if (enhanced) data.defaultPresetId = source.value.slice(9);
        source.value = saved;
        await command('SetManagedGameOptions', data); await loadGames(); notify('音频来源已保存');
      });
      options.append(source);
      const active = (game.profiles || []).find(item => `enhanced:${item.id}` === saved);
      if (active?.hapticDirect) options.append(button('输出强度', () => act(() => openMode(game))));
    } else if (selected === 'dualsense' || selected === 'native') options.append(button('输出强度', () => act(() => openMode(game))));
    const controls = create('div', 'actions');
    controls.append(button('编辑', () => openGame(game)));
    if (!game.hasAdapter) controls.append(button('导入包', () => chooseGpack(game.gameId)));
    controls.append(button('删除', () => act(async () => {
      if (!confirm(`删除「${game.name}」的游戏识别配置？已安装的适配包会保留。`)) return;
      await command('DeleteManagedGame', { gameId: game.gameId }); await loadGames(); notify('已删除游戏识别配置');
    })));
    row.append(title, modes, options, controls); $('game-list').append(row);
  }
}

function openGame(game = null) {
  editingGame = game; $('game-form').reset();
  $('game-dialog-title').textContent = game ? '编辑游戏识别' : '新增游戏';
  $('game-name').value = game?.name || '';
  $('game-path-field').hidden = $('browse-game').hidden = Boolean(game);
  $('game-exes-field').hidden = $('game-hints-field').hidden = !game;
  $('game-path').required = !game; $('game-exes').required = Boolean(game);
  $('game-exes').value = game?.executables?.join(', ') || '';
  $('game-hints').value = game?.pathHints?.join('\n') || '';
  $('game-dialog').showModal();
}
function chooseGpack(gameId = '') { importTarget = gameId; $('gpack-file').value = ''; $('gpack-file').click(); }
$('game-search').oninput = renderGames;
$('add-game').onclick = () => openGame();
$('import-game').onclick = () => chooseGpack();
$('cancel-game').onclick = () => $('game-dialog').close();
$('game-dialog').onclose = () => { browseVersion++; $('browse-game').disabled = false; };
$('browse-game').onclick = async () => {
  const version = ++browseVersion;
  $('browse-game').disabled = true;
  try {
    const { ticket } = await command('ChooseGameExecutable');
    for (let attempt = 0; attempt < 240 && version === browseVersion; attempt++) {
      await new Promise(resolve => setTimeout(resolve, 300));
      const result = await command('GetExecutableSelection', { ticket });
      if (version !== browseVersion) return;
      if (!result.done) continue;
      if (result.path) {
        $('game-path').value = result.path;
        if (!$('game-name').value) $('game-name').value = result.path.split(/[\\/]/).at(-1).replace(/\.exe$/i, '');
      }
      return;
    }
  } catch (error) { notify(error.message, true); }
  finally { if (version === browseVersion) $('browse-game').disabled = false; }
};
$('game-form').onsubmit = event => {
  event.preventDefault();
  void act(async () => {
    const name = $('game-name').value.trim();
    if (editingGame) {
      const executables = $('game-exes').value.split(/[,;，\n]+/).map(part => part.trim()).filter(Boolean);
      const pathHints = $('game-hints').value.split(/\r?\n/).map(part => part.trim()).filter(Boolean);
      await command('SaveManagedGameRecognition', { gameId: editingGame.gameId, name, executables, pathHints });
    } else {
      await command('CreateGameFromExecutable', { path: $('game-path').value.trim().replace(/^"|"$/g, ''), name });
    }
    $('game-dialog').close(); await loadGames(); notify('游戏识别已保存');
  });
};
$('gpack-file').onchange = () => act(async () => {
  const file = $('gpack-file').files[0];
  if (!file) return;
  if (!/\.gpack$/i.test(file.name) || file.size > 64 * 1024 * 1024) throw Error('请选择 64 MiB 以内的 .gpack 文件。');
  if (!confirm(`导入「${file.name}」？GPack 可能含运行程序，请确认来源可信。`)) return;
  await post('/audio-link/adapter', file, importTarget ? { gameId: importTarget } : {});
  await loadGames(); notify('GPack 已导入');
});
async function openMode(game) {
  const query = { gameId: game.gameId, mode: game.selectedMode };
  const { profile: raw } = await get('/mode-profile', query);
  editingMode = { query, raw };
  $('mode-title').textContent = `${game.name} · 输出强度`;
  $('mode-grip').value = Math.round((raw.gripGain ?? 1) * 100);
  $('mode-trigger').value = Math.round((raw.triggerGain ?? 1) * 100);
  $('mode-dialog').showModal();
}
$('cancel-mode').onclick = () => $('mode-dialog').close();
$('mode-form').onsubmit = event => {
  event.preventDefault();
  void act(async () => {
    const { query, raw } = editingMode;
    await post('/mode-profile', { ...raw, gripGain: $('mode-grip').valueAsNumber / 100, triggerGain: $('mode-trigger').valueAsNumber / 100 }, query);
    $('mode-dialog').close(); notify('模式强度已保存');
  });
};

function dsGames() {
  return (link.games || []).filter(game => !isTestGame(game) && (game.selectedMode === 'dualsense' || game.modeCapabilities?.some(item => item.id === 'dualsense' && item.available)));
}

function renderDualSense() {
  if (page !== 'dualsense' && !dsTesting) return;
  const ready = app.phase === 'ready';
  const runtime = link.runtime || {};
  const requested = runtime.requestedMode || link.selectedMode;
  const session = requested === 'dualsense';
  const restoring = ['recovering', 'stopping'].includes(runtime.phase);
  const active = session && !restoring && runtime.phase === 'active';
  const phase = !ready ? '等待引擎' : restoring ? '正在恢复设备' : !session ? '未启动' : active ? '虚拟手柄已就绪' : phases[runtime.phase] || '等待会话';
  const activeTitle = dsTest.gameId && dsTest.gameId === link.gameId ? '独立 DS 测试会话' : link.gameName;
  const dsFeedback = link.xdsSource || {};
  $('ds-status').textContent = phase;
  $('ds-target').textContent = (session || restoring) && activeTitle ? activeTitle : '—';
  $('ds-status-hint').textContent = session || restoring ? (runtime.reason || '保持 USB 有线连接，等待 Fusion 更新设备状态。') : '使用 USB 有线连接手柄。';
  $('ds-feedback').textContent = active ? (dsFeedback.audioFrames > 0 ? '已收到游戏触觉音频' : dsFeedback.rumbleFrames > 0 ? '已收到基础震动数据' : '等待触觉数据') : '—';
  $('ds-driver-state').textContent = $('driver-state').textContent;
  $('ds-check-driver').disabled = !ready || app.noDevice || mutating;

  const games = dsGames();
  const select = $('ds-game');
  const signature = JSON.stringify(games.map(game => [game.gameId, game.name]));
  if (signature !== select.dataset.signature) {
    select.replaceChildren(new Option(games.length ? '选择要绑定的游戏' : '暂无可配置游戏', ''), ...games.map(game => new Option(game.name, game.gameId)));
    select.dataset.signature = signature;
  }
  if (!games.some(game => game.gameId === dsGameID)) dsGameID = games.find(game => game.gameId === link.gameId)?.gameId || '';
  select.value = dsGameID;
  select.disabled = !ready || !games.length || mutating;
  const game = games.find(item => item.gameId === dsGameID);
  const configured = game?.selectedMode === 'dualsense';
  const supportsDS = game?.modeCapabilities?.some(item => item.id === 'dualsense' && item.available);
  $('ds-game-mode').textContent = game ? `已保存模式 · ${modeNames[game.selectedMode] || '游戏音频'}` : '';
  $('ds-enable').disabled = !ready || !supportsDS || configured || mutating;
  $('ds-disable').disabled = !ready || !configured || mutating;
  $('ds-gains').disabled = !ready || !configured || mutating;

  const running = Boolean(dsTest.running);
  $('ds-test-status').textContent = running && !session && !restoring ? '等待 Fusion 识别独立测试窗口' : phase;
  $('ds-test-hint').textContent = running ? '保持测试窗口开启。用 Alt+Tab 回到浏览器后按一下手柄，测试完成后结束会话。' : restoring ?
    '请保持 USB 连接，等待实体手柄恢复。' : session ? '请按一下手柄，让浏览器发现 DualSense。' : '绑定的游戏进入 DS 模式后可直接测试，也可单独启动测试会话。';
  $('ds-test-start').hidden = running;
  $('ds-test-stop').hidden = !running;
  $('ds-test-start').disabled = !ready || app.noDevice || !link.workEnabled || session || restoring || mutating;
  $('ds-test-stop').disabled = mutating;
}
$('ds-game').onchange = () => { dsGameID = $('ds-game').value; renderDualSense(); };
$('ds-enable').onclick = () => act(async () => {
  if (!dsGameID) return;
  if (!(await checkDriver()).ready) throw Error('USBip 驱动未就绪，请在「驱动与设置」中安装或修复。');
  await command('SetManagedGameOptions', { gameId: dsGameID, selectedMode: 'dualsense' });
  link = await get('/audio-link/state');
  notify('DS 兼容已保存，Fusion 识别到该游戏后切换。');
});
$('ds-disable').onclick = () => act(async () => {
  if (!dsGameID) return;
  await command('SetManagedGameOptions', { gameId: dsGameID, selectedMode: 'audio' });
  link = await get('/audio-link/state');
  notify('已切回游戏音频。若虚拟手柄正在退出，请保持 USB 连接。');
});
$('ds-gains').onclick = () => act(() => openMode(dsGames().find(game => game.gameId === dsGameID)));
$('ds-check-driver').onclick = () => act(async () => { await checkDriver(); notify(`USBip：${$('driver-state').textContent}`); });
$('ds-test-start').onclick = () => act(async () => {
  if (!(await checkDriver()).ready) throw Error('USBip 驱动未就绪，请在「驱动与设置」中安装或修复。');
  dsTest = await post('/app/ds-test', { action: 'start' });
  notify('已打开独立 DS 测试窗口，待 Fusion 识别后可切回浏览器。');
});
$('ds-test-stop').onclick = () => act(async () => {
  dsTest = await post('/app/ds-test', { action: 'stop' });
  link = await get('/audio-link/state');
  notify('DS 测试窗口已结束，请保持 USB 连接直到设备恢复。');
});

const fields = [
  ['握把触觉方案', 'grip.mix.grip.profile', 'grip_dsp'],
  ['扳机触觉方案', 'trigger.mix.trigger.profile', 'trigger_dsp'],
  ['原生震动融合', 'grip.mix.fusion.profile', 'fusion_dsp'],
  ['自动音量方案', 'autoGain.profile', 'auto_gain'],
  ['对白抑制方案', 'voiceVad.profile', 'voice_vad'],
  ['固定输入增益（dB）', 'autoGain.fixedGainDb', [-6, 12, 1]],
  ['握把处理强度', 'grip.mix.grip.gain', [0, 2, .01]],
  ['扳机处理强度', 'trigger.mix.trigger.gain', [0, 2, .01]],
  ['扳机接入（ms）', 'runtime.triggerAttackMs', [0, 1000, 1]],
  ['扳机保持（ms）', 'runtime.triggerHoldMs', [0, 3000, 1]],
  ['扳机释放（ms）', 'runtime.triggerReleaseMs', [0, 1000, 1]],
  ['扳机触发时降低握把（%）', 'runtime.triggerDuckGripPct', [0, 100, 1]],
  ['启用自动增益', 'autoGain.enabled', true],
  ['启用对白抑制', 'voiceVad.enabled', true],
  ['启用握把 DSP', 'grip.mix.grip.enabled', true],
  ['启用扳机 DSP', 'trigger.mix.trigger.enabled', true],
  ['融合游戏原生握把震动', 'grip.mix.fusion.enabled', true],
];
let profileID = 'default', draftDirty = false, profileRequest = 0, recording = {}, driver = {};
function valueAt(root, path) { return path.split('.').reduce((node, key) => node?.[key], root); }
function setAt(root, path, value) {
  const keys = path.split('.');
  const last = keys.pop();
  const parent = keys.reduce((node, key) => (node[key] ||= {}), root);
  parent[last] = value;
}
async function loadTuning() {
  const [catalog, options] = await Promise.all([get('/user/profiles'), get('/user/options')]);
  profileOptions = options.dspProfiles || {};
  const select = $('profile-select');
  select.replaceChildren();
  for (const item of catalog.profiles || []) {
    if (!isTestGameID(item.id.replace(/^game-/, ''))) select.add(new Option(item.id === 'default' ? '系统默认' : item.displayName, item.id));
  }
  if (![...select.options].some(option => option.value === profileID)) profileID = 'default';
  select.value = profileID;
  select.disabled = false;
  refreshGains();
  if (!draftDirty || !profile) await loadProfile(profileID);
}
async function loadDiagnostics() {
  const startup = get('/app/startup').then(state => {
    $('start-at-login').checked = state.enabled;
    $('start-at-login').disabled = false;
  });
  if (app.phase === 'ready') {
    const preferences = get('/release/preferences').then(state => {
      $('record-enabled').disabled = false;
      $('record-enabled').checked = state.recordingEnabled;
      return pollRecorder();
    });
    await Promise.all([startup, preferences, checkDrivers().catch(() => {})]);
  } else await Promise.all([startup, checkHidHide()]);
}
async function loadProfile(id) {
  const seq = ++profileRequest;
  const incoming = (await get('/user/profile', { id })).profile;
  if (seq !== profileRequest) return;
  profileID = id; profile = incoming; draftDirty = false;
  $('profile-select').value = id;
  renderProfile();
}
function renderProfile() {
  $('profile-fields').replaceChildren();
  for (const [title, path, type] of fields) {
    const current = valueAt(profile, path);
    const label = create('label', type === true ? 'check-row' : 'field');
    const input = create(typeof type === 'string' ? 'select' : 'input');
    if (type === true) {
      input.type = 'checkbox'; input.checked = Boolean(current); label.append(input, title);
    } else {
      label.append(title, input);
      if (Array.isArray(type)) {
        input.type = 'number'; [input.min, input.max, input.step] = type;
        input.value = current ?? ''; input.required = current !== undefined;
      } else {
        for (const entry of profileOptions[type] || []) input.add(new Option(entry.displayName, entry.ref));
        if (current && ![...input.options].some(option => option.value === current)) input.add(new Option(current, current));
        if (!current) input.add(new Option('使用默认', ''));
        input.value = current || '';
      }
    }
    input.dataset.path = path;
    input.oninput = () => { draftDirty = true; $('save-profile').disabled = offlinePreview; };
    $('profile-fields').append(label);
  }
  $('save-profile').disabled = offlinePreview || !draftDirty;
  $('reload-profile').disabled = false;
}
function setOfflinePreview(enabled) {
  if (enabled !== offlinePreview) {
    if (enabled) {
      previewBackup = { profile: draftDirty && profile ? formProfile() : profile, profileID, draftDirty };
      profile = profile ? structuredClone(profile) : null;
      draftDirty = false;
    } else {
      if (previewBackup?.profile) ({ profile, profileID, draftDirty } = previewBackup);
      else { profile = null; draftDirty = false; }
      previewBackup = null;
      profileRequest++;
    }
    offlinePreview = enabled;
    if (profile) renderProfile();
  }
  $('preview-banner').hidden = !enabled;
  $('save-profile').hidden = enabled;
}
function formProfile() {
  const draft = structuredClone(profile);
  for (const control of $('profile-fields').querySelectorAll('[data-path]')) {
    const value = control.type === 'checkbox' ? control.checked : control.type === 'number' ? control.valueAsNumber : control.value;
    if (typeof value !== 'number' || Number.isFinite(value)) {
      if (value !== '' || valueAt(draft, control.dataset.path) !== undefined) setAt(draft, control.dataset.path, value);
    }
  }
  return draft;
}
$('profile-select').onchange = async () => {
  const requested = $('profile-select').value;
  if (draftDirty && !confirm('放弃当前配置中未保存的修改？')) { $('profile-select').value = profileID; return; }
  try { await loadProfile(requested); } catch (error) { $('profile-select').value = profileID; notify(error.message, true); }
};
$('reload-profile').onclick = () => act(() => loadProfile(profileID));
$('tuning').onsubmit = event => {
  event.preventDefault();
  if (offlinePreview) return;
  void act(async () => {
    const id = profileID;
    const draft = formProfile();
    if (id === 'default') draft.enabled = (await get('/user/profile', { id })).profile.enabled;
    await saveProfile(id, draft);
    if (id === profileID) await loadProfile(id);
    notify('触觉参数已保存');
  });
};
$('export-profile').onclick = () => {
  if (!profile) { notify('请先加载一份触觉配置。', true); return; }
  const preset = selectedPreset();
  if (!preset && !$('tuning').reportValidity()) return;
  const url = URL.createObjectURL(new Blob([JSON.stringify(preset?.profile || formProfile(), null, 2)], { type: 'application/json' }));
  const anchor = create('a'); anchor.href = url; anchor.download = `${(preset?.name || profileID).replace(/[<>:"/\\|?*]/g, '_')}.json`; anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 5000);
};
$('import-profile').onclick = () => { $('profile-file').value = ''; $('profile-file').click(); };
$('profile-file').onchange = () => act(async () => {
  const file = $('profile-file').files[0];
  if (!file) return;
  if (!profile || file.size > 512 * 1024) throw Error('请先打开目标配置，并选择 512 KiB 以内的 JSON。');
  const incoming = JSON.parse(await file.text());
  if (incoming?.schemaVersion !== 2 || !incoming.grip?.mix?.grip || !incoming.trigger?.mix?.trigger) throw Error('JSON 需要使用 Fusion v2 音频配置格式。');
  if (draftDirty && !confirm('以导入内容替换当前未保存的编辑？')) return;
  profile = { ...incoming, id: profileID, enabled: profile.enabled, displayName: profile.displayName };
  draftDirty = true; renderProfile(); notify('已载入编辑区，请确认后保存。');
  location.hash = 'tuning';
});

let savedPresets = { revision: 0, presets: [] };
const selectedPreset = () => savedPresets.presets.find(preset => preset.id === $('saved-presets').value);
function renderSavedPresets(selected = $('saved-presets').value) {
  const select = $('saved-presets');
  select.replaceChildren(...savedPresets.presets.map(preset => new Option(preset.name, preset.id)));
  if (savedPresets.presets.some(preset => preset.id === selected)) select.value = selected;
  select.disabled = !savedPresets.presets.length;
  if (select.disabled) select.add(new Option('暂无预设', ''));
  for (const id of ['preset-load', 'preset-rename', 'preset-delete']) $(id).disabled = select.disabled;
  $('preset-create').disabled = !profile;
}
async function loadSavedPresets() {
  savedPresets = await get('/app/presets');
  renderSavedPresets();
}
async function updateSavedPresets(change) {
  try { savedPresets = await post('/app/presets', { revision: savedPresets.revision, ...change }); }
  catch (error) { await loadSavedPresets().catch(() => {}); throw error; }
  renderSavedPresets(change.action === 'create' ? savedPresets.presets.at(-1)?.id : change.id);
}
$('preset-create').onclick = () => act(async () => {
  if (!$('tuning').reportValidity()) return;
  const name = prompt('为这份触觉预设命名');
  if (!name?.trim()) return;
  await updateSavedPresets({ action: 'create', name, profile: formProfile() });
  notify('预设已保存');
});
$('preset-load').onclick = () => act(async () => {
  const preset = selectedPreset();
  if (!preset) return;
  if (draftDirty && !confirm('以选定预设替换当前未保存的编辑？')) return;
  profile = { ...structuredClone(preset.profile), id: profileID, enabled: profile.enabled, displayName: profile.displayName };
  draftDirty = true; renderProfile(); notify('预设已载入编辑区，请确认后保存。');
  location.hash = 'tuning';
});
$('preset-rename').onclick = () => act(async () => {
  const preset = selectedPreset();
  if (!preset) return;
  const name = prompt('输入新的预设名称', preset.name);
  if (!name?.trim() || name.trim() === preset.name) return;
  await updateSavedPresets({ action: 'rename', id: preset.id, name });
  notify('预设已重命名');
});
$('preset-delete').onclick = () => act(async () => {
  const preset = selectedPreset();
  if (!preset || !confirm(`删除预设「${preset.name}」？`)) return;
  await updateSavedPresets({ action: 'delete', id: preset.id });
  notify('预设已删除');
});
$('system-audio').onchange = () => act(async () => {
  const enabled = $('system-audio').checked;
  link = await get('/audio-link/state');
  await sessionCommand('SetSystemMode', { mode: enabled ? 'audio' : 'off', gameId: 'system' });
  link = await get('/audio-link/state');
  notify(enabled ? '默认系统音频已开启' : '默认系统音频已暂停');
});

function refreshGains() {
  const enabled = (link.runtime?.activeMode || link.selectedMode || 'audio') === 'audio';
  for (const input of $('gains').querySelectorAll('input')) {
    const value = info.motors?.[input.dataset.key];
    input.disabled = offlinePreview || !Number.isFinite(value) || !enabled;
    if (document.activeElement === input) continue;
    if (!input.disabled) input.value = value;
    input.nextElementSibling.value = input.disabled ? '—' : `${value} dB`;
  }
  const devices = link.physicalDevice?.devices || [];
  $('output-device-field').hidden = devices.length < 2;
  const select = $('output-device');
  select.disabled = offlinePreview;
  const signature = JSON.stringify(devices);
  if (select.dataset.devices !== signature) {
    select.replaceChildren(new Option('自动选择', ''));
    for (const device of devices) if (device.key) select.add(new Option(device.name || device.key, device.key));
    select.dataset.devices = signature;
  }
  if (document.activeElement !== select) select.value = link.physicalDevice?.selectedKey || '';
}
$('output-device').onchange = () => act(async () => {
  await post('/audio-link/device', { key: $('output-device').value });
  link = await get('/audio-link/state'); refreshGains(); notify('输出设备已更新');
});
async function checkDriver() {
  driver = await get('/xds/driver');
  $('driver-state').textContent = driver.ready ? '已就绪' : ({ missing: '未安装', repair: '需要修复', restart: '等待重启', cancelled: '安装已取消' })[driver.state] || driver.reason || '未就绪';
  $('driver-install').hidden = driver.state !== 'missing';
  return driver;
}
async function checkHidHide() {
  const status = await get('/app/hidhide').catch(() => ({}));
  $('hidhide-state').textContent = status.installed === true ? '已安装 · 非必需' : status.installed === false ? '未安装 · 非必需' : '无法检测 · 非必需';
}
const checkDrivers = () => Promise.all([checkDriver(), checkHidHide()]);
$('driver-check').onclick = () => act(async () => { await checkDrivers(); notify(`USB/IP：${$('driver-state').textContent}`); });
$('driver-install').onclick = () => act(async () => {
  if (!confirm('打开 USBip 安装器？Windows 可能会请求管理员授权。')) return;
  const result = await post('/xds/install');
  if (result.state === 'restart') {
    $('driver-state').textContent = '等待重启'; notify('安装完成，请重启 Windows 后使用 XDS。');
  } else { await checkDriver(); notify(result.reason || $('driver-state').textContent); }
});
$('start-at-login').onchange = async () => {
  const input = $('start-at-login');
  const enabled = input.checked;
  input.disabled = true;
  try {
    const state = await post('/app/startup', { enabled });
    input.checked = state.enabled;
    notify(state.enabled ? '已开启随 Windows 启动' : '已关闭随 Windows 启动');
  } catch (error) { input.checked = !enabled; notify(error.message, true); }
  finally { input.disabled = false; }
};

async function pollRecorder() {
  if (app.phase !== 'ready' || page !== 'settings') return;
  try {
    recording = await get('/session/record/status');
    $('record').disabled = !$('record-enabled').checked || (!recording.ready && !recording.running);
    $('record').textContent = recording.running ? '停止录制' : '开始录制';
    $('record-status').textContent = recording.running ? `已录制 ${Number(recording.elapsedSec || 0).toFixed(1)} 秒` : (recording.error || recording.folder || '');
  } catch (error) { $('record').disabled = true; $('record-status').textContent = error.message; }
}
$('record-enabled').onchange = () => act(async () => {
  try { await post('/release/preferences', { recordingEnabled: $('record-enabled').checked }); }
  catch (error) { $('record-enabled').checked = !$('record-enabled').checked; throw error; }
  await pollRecorder();
});
$('record').onclick = () => act(async () => {
  const date = new Date().toISOString().replace(/[:.]/g, '-');
  await post(recording.running ? '/session/record/stop' : '/session/record/start', recording.running ? {} : { name: `fly-${date}`, seconds: 30, tags: [] });
  await pollRecorder();
});
$('quit').onclick = () => act(async () => {
  if (!confirm('退出 FLY-Haptics 并停止当前触觉会话？')) return;
  await post('/app/quit'); notify('正在退出 FLY-Haptics');
});

let lastWave = null, lastWaveMode = '', xdsSession = '', xdsCursor = 0, xdsBins = [], nativeEnd = -1, nativeEpoch;
async function pollWave() {
  if (document.hidden || (page !== 'overview' && page !== 'dualsense')) return;
  const runtimeMode = link.runtime?.activeMode || link.selectedMode || 'audio';
  const mode = page === 'dualsense' ? 'dualsense' : runtimeMode;
  if (mode !== lastWaveMode) { lastWave = null; xdsSession = ''; xdsCursor = 0; xdsBins = []; nativeEnd = -1; lastWaveMode = mode; }
  const operating = app.phase === 'ready' && link.connected && runtimeMode === mode && (link.workEnabled || mode === 'native');
  try {
    if (!operating) lastWave = null;
    else if (mode === 'audio') {
      const packet = await get('/audio-link/wave');
      const bins = packet.wave || [];
      lastWave = bins.length ? { bins, end: packet.waveNow, window: 2000 / (packet.waveBucketMs || 10) } : null;
    } else if (mode === 'native') {
      const packet = await get('/native/wave');
      const values = packet.samples || [];
      const end = Number(packet.endSample || 0);
      if (nativeEpoch !== packet.epoch || end < nativeEnd) { nativeEpoch = packet.epoch; nativeEnd = -1; lastWave = null; }
      if (packet.phase !== 'active') lastWave = null;
      else if (end > nativeEnd && values.length) {
        const bins = [];
        for (let i = Math.max(0, values.length - 2000); i < values.length; i += 10) {
          const tick = [end - values.length + i, 1, -1, 1, -1];
          for (const sample of values.slice(i, i + 10)) {
            for (let lane = 0; lane < 2; lane++) {
              const value = Number(sample?.[lane]) || 0;
              tick[1 + lane * 2] = Math.min(tick[1 + lane * 2], value);
              tick[2 + lane * 2] = Math.max(tick[2 + lane * 2], value);
            }
          }
          bins.push(tick);
        }
        lastWave = { bins, end, window: 2000, expires: performance.now() + 1000 };
        nativeEnd = end;
      }
    } else if (mode === 'dualsense') {
      const packet = await get('/xds/wave', { after: xdsCursor, session: xdsSession });
      if (packet.session !== xdsSession) { xdsSession = packet.session || ''; xdsBins = []; xdsCursor = 0; lastWave = null; }
      if (packet.phase !== 'active') lastWave = null;
      if (packet.phase === 'active' && packet.bins?.length) {
        const existing = new Map(xdsBins.map(bin => [bin[0], bin]));
        for (const bin of packet.bins) existing.set(bin[0], bin);
        xdsBins = [...existing.values()].slice(-250);
        xdsCursor = packet.cursor ?? xdsBins.at(-1)[0];
        lastWave = { bins: xdsBins, end: packet.waveNowMs ?? xdsCursor, window: 2000, expires: performance.now() + 1000 };
      }
    } else lastWave = null;
  } catch { lastWave = null; }
  drawWave();
}
function drawWave() {
  const wave = lastWave?.expires < performance.now() ? null : lastWave;
  const canvas = $('wave');
  const scale = devicePixelRatio || 1;
  const width = Math.round(canvas.clientWidth * scale), height = Math.round(canvas.clientHeight * scale);
  if (!width || !height) return;
  if (canvas.width !== width || canvas.height !== height) { canvas.width = width; canvas.height = height; }
  const ctx = canvas.getContext('2d');
  ctx.clearRect(0, 0, width, height); ctx.lineWidth = scale;
  ctx.strokeStyle = '#d9e3f2'; ctx.beginPath();
  for (let i = 0; i <= 8; i++) { const x = i * width / 8; ctx.moveTo(x, 0); ctx.lineTo(x, height); }
  for (let i = 1; i < 4; i++) { const y = i * height / 4; ctx.moveTo(0, y); ctx.lineTo(width, y); }
  ctx.stroke();
  $('chart-message').hidden = Boolean(wave);
  $('chart-message').textContent = app.phase !== 'ready' ? '等待引擎' : !link.workEnabled && lastWaveMode !== 'native' ? '触觉反馈已暂停' : '等待信号';
  $('signal-status').textContent = wave ? '实时采样' : '等待数据';
  if (!wave) return;
  const max = value => Math.max(-1, Math.min(1, value));
  for (const [lane, color] of [[1, '#2857d6'], [3, '#167652']]) {
    ctx.strokeStyle = color; ctx.beginPath();
    for (const bin of wave.bins) {
      if (!Array.isArray(bin) || ![bin[0], bin[lane], bin[lane + 1]].every(Number.isFinite)) continue;
      const x = (1 - (wave.end - bin[0]) / wave.window) * (width - 1);
      if (x < 0 || x >= width) continue;
      ctx.moveTo(x, height * (.5 - max(bin[lane]) * .42));
      ctx.lineTo(x, height * (.5 - max(bin[lane + 1]) * .42) + 1);
    }
    ctx.stroke();
  }
}

buildOverview();
const setTesterMode = setupTester(notify);
window.addEventListener('hashchange', navigate);
navigate();
new ResizeObserver(drawWave).observe($('wave'));
void refresh();
setInterval(refresh, 850);
setInterval(pollRecorder, 1000);
async function waveLoop() { await pollWave(); setTimeout(waveLoop, 100); }
void waveLoop();
