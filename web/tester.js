const $ = id => document.getElementById(id);
const standardLabels = ['A', 'B', 'X', 'Y', 'LB', 'RB', 'LT', 'RT', 'View', 'Menu', 'LS', 'RS', '↑', '↓', '←', '→', 'Home'];
const dualSenseLabels = ['×', '○', '□', '△', 'L1', 'R1', 'L2', 'R2', 'Create', 'Options', 'L3', 'R3', '↑', '↓', '←', '→', 'PS', '触摸板'];
const isDualSense = id => /dual\s*sense|054c.*(?:0ce6|0df2)|(?:0ce6|0df2).*054c/i.test(id);
const number = value => Number.isFinite(value) ? value : 0;
const padKey = pad => `${pad.index}:${pad.id}`;
const dsCircles = [[0, 825, 349, 25], [1, 878, 295, 25], [2, 773, 294, 25], [3, 825, 244, 25],
  [10, 490, 396, 45], [11, 712, 396, 45], [12, 374, 255, 21], [13, 374, 335, 21], [14, 334, 295, 21], [15, 414, 295, 21]];
const dsRects = [[4, 329, 139, 90, 24], [5, 781, 139, 90, 24], [6, 329, 104, 90, 28], [7, 781, 104, 90, 28],
  [8, 422, 199, 19, 35], [9, 758, 199, 19, 35], [16, 577, 373, 47, 39], [17, 469, 203, 262, 106]];

function addMarkers() {
  const container = $('ds-markers');
  const markers = [];
  for (const [tag, attributes, items] of [['circle', ['cx', 'cy', 'r'], dsCircles], ['rect', ['x', 'y', 'width', 'height'], dsRects]]) {
    for (const [index, ...bounds] of items) {
      const shape = document.createElementNS(container.namespaceURI, tag);
      attributes.forEach((key, item) => shape.setAttribute(key, bounds[item]));
      if (tag === 'rect') shape.setAttribute('rx', '10');
      shape.dataset.button = index;
      container.append(shape);
      markers[index] = shape;
    }
  }
  return markers;
}

export function setupTester(notify) {
  const select = $('pad-select');
  const buttonGrid = $('pad-buttons');
  const canvases = [...document.querySelectorAll('.sticks canvas')];
  const readings = [...document.querySelectorAll('.sticks small')];
  const triggers = ['lt', 'rt'];
  const rumbleButtons = [...document.querySelectorAll('[data-rumble]')];
  const markers = addMarkers();
  let back = false, signature = '', current = null, active = '', run = false, dsMode = false;
  const selections = { native: '', ds: '' };
  let seen = new Set(), bins = [[], []];
  function clear() {
    seen = new Set(); bins = [[], []];
    buttonGrid.replaceChildren();
    markers.forEach(marker => marker.classList.remove('pressed'));
  }
  $('reset-tester').onclick = clear;
  $('pad-side').onclick = () => {
    back = !back;
    $('test-photo').src = `assets/apex6-pro-${back ? 'back' : 'front'}.webp`;
    $('test-photo').alt = back ? '八爪鱼 6 Pro 背面' : '八爪鱼 6 Pro 正面';
    $('pad-side').textContent = back ? '显示正面' : '显示背面';
  };
  select.onchange = () => { selections[dsMode ? 'ds' : 'native'] = select.value; };
  for (const button of rumbleButtons) {
    button.onclick = async () => {
      try {
        const actuator = current?.vibrationActuator;
        if (!actuator) throw Error('浏览器未提供震动接口。');
        const channel = button.dataset.rumble;
        const effect = channel.endsWith('Trigger') ? 'trigger-rumble' : 'dual-rumble';
        const result = await actuator.playEffect(effect, {
          duration: 280, startDelay: 0,
          strongMagnitude: channel === 'left' || channel === 'both' ? .35 : 0,
          weakMagnitude: channel === 'right' || channel === 'both' ? .25 : 0,
          leftTrigger: channel === 'leftTrigger' ? .3 : 0,
          rightTrigger: channel === 'rightTrigger' ? .3 : 0,
        });
        if (result !== 'complete') throw Error('震动未完成，请确认设备仍连接。');
        notify(`已发送震动 · ${button.textContent}`);
      } catch (error) { notify(error.message, true); }
    };
  }

  function poll() {
    if ($('tester').hidden || document.hidden) { run = false; return; }
    let pads = [];
    try { pads = Array.from(navigator.getGamepads?.() || []).filter(pad => pad?.connected && isDualSense(pad.id) === dsMode); } catch { /* a browser may restrict gamepad access */ }
    const list = pads.map(padKey).join('\n');
    if (signature !== list || !select.options.length) {
      signature = list;
      select.replaceChildren(...pads.map(pad => new Option(pad.id, padKey(pad))));
      if (!pads.length) select.add(new Option(dsMode ? '未检测到 DualSense' : '未检测到手柄', ''));
      select.disabled = !pads.length;
      const chosen = selections[dsMode ? 'ds' : 'native'];
      if (pads.some(pad => padKey(pad) === chosen)) select.value = chosen;
    }
    current = pads.find(pad => padKey(pad) === select.value) || null;
    const key = current ? padKey(current) : '';
    if (active !== key) { active = key; clear(); }
    $('pad-state').textContent = current?.id || (dsMode ? 'DS 会话就绪后请按一下手柄' : '请在手柄上按任意键');
    $('pad-map').textContent = current ? (current.mapping === 'standard' ? (dsMode ? 'DualSense 标准输入' : '标准映射输入') : '浏览器原始映射') : '等待浏览器读取手柄';
    const rumble = current?.vibrationActuator;
    for (const button of rumbleButtons) {
      const trigger = button.dataset.rumble.endsWith('Trigger');
      if (trigger) {
        button.hidden = !rumble?.effects?.includes('trigger-rumble');
        button.disabled = button.hidden || !rumble?.playEffect;
      } else button.disabled = !rumble?.playEffect || (rumble.effects && !rumble.effects.includes('dual-rumble'));
    }
    const buttons = current?.buttons || [];
    if (buttonGrid.children.length !== buttons.length) {
      buttonGrid.replaceChildren();
      const labels = dsMode ? dualSenseLabels : standardLabels;
      for (let i = 0; i < buttons.length; i++) {
        const span = document.createElement('span');
        span.textContent = current.mapping === 'standard' ? labels[i] || `B${i}` : `B${i}`;
        buttonGrid.append(span);
      }
    }
    for (const [i, input] of buttons.entries()) {
      if (input.pressed) seen.add(i);
      const indicator = buttonGrid.children[i];
      indicator.classList.toggle('pressed', input.pressed);
      indicator.classList.toggle('seen', seen.has(i));
    }
    if (dsMode) markers.forEach((marker, index) => marker.classList.toggle('pressed', current?.mapping === 'standard' && Boolean(buttons[index]?.pressed)));
    const axes = current?.axes || [];
    for (let i = 0; i < 2; i++) {
      const x = number(axes[i * 2]), y = number(axes[i * 2 + 1]);
      const available = axes.length > i * 2 + 1;
      drawStick(canvases[i], readings[i], bins[i], x, y, available);
      const trigger = buttons[6 + i];
      const visibleTrigger = current?.mapping === 'standard' ? trigger : null;
      $(`input-${triggers[i]}`).value = visibleTrigger?.value || 0;
      $(`value-${triggers[i]}`).value = visibleTrigger ? `${Math.round(visibleTrigger.value * 100)}%` : '—';
    }
    const raw = $('pad-raw');
    if (raw.parentElement.open) raw.textContent = current ? `轴 ${Array.from(axes, value => value.toFixed(3)).join('  ')}\n按键 ${Array.from(buttons, value => value.value.toFixed(3)).join('  ')}` : '未连接';
    requestAnimationFrame(poll);
  }
  function wake() {
    if (run || $('tester').hidden || document.hidden) return;
    run = true; requestAnimationFrame(poll);
  }
  window.addEventListener('hashchange', () => setTimeout(wake, 0));
  document.addEventListener('visibilitychange', wake);
  setTimeout(wake, 0);
  return enabled => {
    if (dsMode !== enabled) {
      dsMode = enabled; signature = ''; active = ''; current = null; clear();
      select.replaceChildren();
    }
    $('test-photo').hidden = $('pad-side').hidden = dsMode;
    $('ds-diagram').toggleAttribute('hidden', !dsMode);
    $('ds-pad-note').hidden = !dsMode;
    $('input-lt').parentElement.firstChild.textContent = dsMode ? 'L2 ' : 'LT ';
    $('input-rt').parentElement.firstChild.textContent = dsMode ? 'R2 ' : 'RT ';
    wake();
  };
}

function drawStick(canvas, text, bins, x, y, available) {
  const ctx = canvas.getContext('2d'), c = canvas.width / 2, r = c - 13;
  const radius = Math.hypot(x, y);
  if (available && radius >= .5) {
    const index = Math.min(23, Math.floor((Math.atan2(y, x) + Math.PI) / (Math.PI * 2) * 24));
    bins[index] = Math.max(bins[index] || 0, radius);
  }
  ctx.clearRect(0, 0, c * 2, c * 2);
  ctx.strokeStyle = '#a6b6ce'; ctx.beginPath(); ctx.arc(c, c, r, 0, Math.PI * 2); ctx.stroke();
  ctx.beginPath(); ctx.moveTo(c, 9); ctx.lineTo(c, c * 2 - 9); ctx.moveTo(9, c); ctx.lineTo(c * 2 - 9, c); ctx.stroke();
  ctx.fillStyle = '#168266';
  for (const [index, peak] of bins.entries()) {
    if (!peak) continue;
    const angle = (index + .5) / 24 * Math.PI * 2 - Math.PI;
    ctx.beginPath(); ctx.arc(c + r * peak * Math.cos(angle), c + r * peak * Math.sin(angle), 2, 0, Math.PI * 2); ctx.fill();
  }
  const covered = bins.filter(Boolean);
  if (available) {
    ctx.fillStyle = '#2857d6'; ctx.beginPath(); ctx.arc(c + r * x, c + r * y, 4, 0, Math.PI * 2); ctx.fill();
  }
  const error = covered.length >= 20 ? covered.reduce((sum, peak) => sum + Math.abs(peak - 1), 0) / covered.length * 100 : null;
  text.textContent = !available ? '—' : `X ${x.toFixed(2)} · Y ${y.toFixed(2)} · ${error === null ? `覆盖 ${covered.length}/24` : `圆度偏差 ${error.toFixed(1)}%`}`;
}
