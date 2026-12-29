function feature(i, dir = 0, force = false) {
  if (i === selected && !force) return;
  previous = force ? null : selected;
  direction = dir || ((i - selected + 9) % 9 < 5 ? 1 : -1);
  selected = i;
  chosenAt = now;
  const e = q('#slides');
  e.innerHTML = (previous === null ? '' : slide(previous)) + slide(selected);
  if (previous !== null) e.firstElementChild.inert = true;
  q('.pager span').innerHTML = pageNumber(i);
  q('.hero').setAttribute('aria-label', items[i].name);
}
function pose(el, alpha, x = 0, y = 0, scale = 1, angle = 0) {
  el.style.opacity = lim(alpha);
  el.style.transform = 'translate3d(' + x + 'px,' + y + 'px,0) scale(' + scale + ') rotate(' + angle + 'deg)';
}
function drawHead(t) {
  const first = previous === null, age = reduced ? 10 : t - chosenAt;
  const e = q('#slides');
  if (e.childElementCount > 1) {
    const v = smoothRange(age, 0, .27);
    pose(e.firstElementChild, 1 - v, -direction * 85 * v, -7 * v);
    if (v >= 1) e.firstElementChild.remove();
  }
  const head = e.lastElementChild;
  [...head.children].forEach((child, j) => {
    const a = first ? out(age, .19 + j * .083, .94 + j * .083) : out(age, .19 + j * .055, .71 + j * .055);
    pose(child, a, first ? 0 : 57 * direction * (1 - a), first ? 49 * (1 - a) : 9 * (1 - a));
  });
  if (heroInView) {
    banner(q('.hero canvas'), sceneTime, selected, previous, age, direction, first, dragX, dragY, reduced);
  }
}
let cards = [];
function over(i) {
  if (hover === i) return;
  hover = i;
  enteredAt = now;
  if (i !== -1) cards[i].born = now;
}
function drawOrbit(a, t, birth) {
  const c = a.cv.getContext('2d'), i = a.i, d = items[i], v = a.v, age = t - a.born;
  c.setTransform(1.25, 0, 0, 1.25, 0, 0);
  c.clearRect(0, 0, 472, 179);
  const flash = reduced ? 0 : sin(Math.PI * norm(age, 0, .92));
  const tilt = sin(t * .55 + 1.7 * i);
  c.save();
  c.translate(364 - 10 * v, 89 - 3 * v);
  c.rotate(-.48 + v * .54 + .041 * tilt + (1 - birth) * .95);
  const light = c.createRadialGradient(0, -18, 4, 0, 0, 151);
  light.addColorStop(0, d.hue + '75');
  light.addColorStop(1, d.hue + '00');
  c.globalAlpha = .11 + v * .64;
  c.fillStyle = light;
  c.fillRect(-175, -175, 350, 350);
  c.globalAlpha = 1;
  for (let j = 0; j < 3; j++) {
    c.save();
    c.rotate((j - 1) * .16 + v * .21 * (j - 1) + flash * .68 * (j - 1));
    const rx = (82 + 26 * j) * (1 + v * .135), ry = 56 + 10 * j + v * 3;
    c.beginPath();
    c.ellipse(0, 0, rx, ry, 0, 0, tau);
    c.strokeStyle = d.hue + (v > .35 ? '70' : '42');
    c.lineWidth = 1.04;
    c.stroke();
    const pos = (i * 1.779 + j * 2.2 + t * (.3 + .06 * j) + (1 - birth) * 3.9 +
      (reduced ? 0 : out(age, 0, 1.55) * 5.15 * v)) * (j === 1 ? -1 : 1);
    const x = rx * cos(pos), y = ry * sin(pos);
    const streak = .19 + v * 1.22 + flash * .54;
    for (let p = 0; p < 16; p++) {
      const end = pos - (j === 1 ? -1 : 1) * p * streak / 16;
      c.strokeStyle = d.hue;
      c.globalAlpha = (1 - p / 16) ** 1.6 * (.36 + v * .61);
      c.beginPath();
      c.ellipse(0, 0, rx, ry, 0, j === 1 ? end : end - streak / 16, j === 1 ? end + streak / 16 : end);
      c.lineWidth = 1.25 + .6 * v;
      c.stroke();
    }
    c.globalAlpha = 1;
    glow(c, x, y, 7 + v * 9, d.hue, .51);
    c.fillStyle = '#fff';
    c.beginPath();
    c.arc(x, y, 1.63 + v * 1.34, 0, tau);
    c.fill();
    if (v > .03) glint(c, x, y, 6.5 * v, d.hue, v * .97);
    c.restore();
  }
  c.restore();
  if (v > .09 && !reduced) {
    for (let n = 0; n < 12; n++) {
      const f = (age * .73 + n * .175) % 1, x = 360 + cos(n * 31) * 144 * f, y = 84 + sin(n * 31) * 96 * f;
      glint(c, x, y, (2 + n % 3) * v, d.hue, v * sin(f * Math.PI) ** 2);
    }
  }
}
function drawCard(a, t, age, dt) {
  const i = a.i, delay = .28 + (i % 3) * .084 + Math.floor(i / 3) * .125, b = out(age, delay, delay + .8);
  if (a.shift) {
    const m = a.shift, elapsed = reduced ? 3 : t - m.t, r = inout(norm(elapsed, 0, .55));
    a.x = mix(m.x, m.toX, r);
    a.y = mix(m.y, m.toY, r);
    a.alpha = mix(m.alpha, m.toA, smoothRange(elapsed, m.toA ? .1 : 0, m.toA ? .49 : .26));
    if (r >= 1) a.shift = null;
  }
  const active = hover === i && !dialog, goal = active ? 1 : 0;
  a.v = reduced ? 0 : mix(a.v, goal, 1 - exp(-dt * (active ? 9 : 6.5)));
  const v = a.v;
  a.px = mix(a.px, a.tx, 1 - exp(-dt * 8));
  a.py = mix(a.py, a.ty, 1 - exp(-dt * 8));
  const opacity = a.alpha * norm(age, delay, delay + .35);
  a.el.style.visibility = opacity ? 'visible' : 'hidden';
  if (!opacity) return;
  pose(a.el, opacity, a.x, a.y + (1 - b) * 92 - v * 6, (.89 + .11 * b + .016 * v) * (.84 + .16 * a.alpha));
  if (!a.inView) return;
  a.el.style.zIndex = active ? 4 : a.visible ? 2 : 1;
  a.el.style.setProperty('--a', (v * 91) + '%');
  a.el.style.boxShadow = '0 ' + v * 16 + 'px ' + v * 30 + 'px rgba(8,12,25,' + v * .44 +
    '),0 0 25px color-mix(in srgb,' + items[i].hue + ' ' + v * 15 + '%,transparent)';
  const h = reduced ? 0 : Math.sin(Math.PI * norm(t - a.born, 0, 1.13)),
    bob = reduced ? 0 : sin(t * 1.35 + i * 2.4);
  const delta = out(age, delay + .04, delay + .98), roll = (1 - delta) * -116 + 11 - v * 16 - 13 * h;
  a.obj.style.transform = 'translate3d(' + ((1 - delta) * 96 - v * 13 + v * (a.px - .5) * 17) + 'px,' +
    (bob * 3.6 - v * 5 + v * (a.py - .5) * 23) + 'px,0) rotateX(' + (16 + v * (12 - 45 * a.py) + 3 * bob) +
    'deg) rotateY(' + (-28 + (1 - delta) * 89 + v * (4 + 55 * a.px) + h * 27) + 'deg) rotateZ(' + roll +
    'deg) scale(' + (.79 + .21 * delta + .13 * v + .03 * h) + ')';
  if (!reduced) {
    a.sweep.style.transform = 'translateX(' + (720 * smoothRange(t - a.born, .05, .9)) + 'px) skew(-20deg)';
  }
  a.sweep.style.opacity = h * .8;
  if (!reduced || !a.drawn) drawOrbit(a, reduced ? 0 : t, delta);
  a.drawn = true;
}
function drawInfo() {
  const { i, start, closing } = dialog,
    t = reduced ? 3 : now - start,
    open = closing === null ? 1 : 1 - smoothRange(now - closing, 0, .43);
  if (!open || (reduced && closing !== null)) return hideInfo(true);
  const v = q('#veil'), sheet = q('#sheet'), a = out(t, 0, .69) * open;
  v.style.opacity = lim(norm(t, 0, .22) * open);
  pose(sheet, 1, 0, (1 - a) * 134, .76 + a * .24);
  const sn = q('#sheet .snippet'), b = out(t, .12, 1.06);
  pose(sn, b, 0, 138 * (1 - b), (1.21 + .25 * b) * Math.min(1, sheet.clientWidth / 665));
  const answer = q('#sheet .answer');
  const c = out(t, 1.17, 1.76);
  pose(answer, c, 0, 40 * (1 - c), .84 + .16 * c);
  if (i === 8) {
    const f = out(t, .42, 1.61);
    q('#sheet .book>div:nth-child(2)').style.transform = 'rotateY(' + (-169 * (1 - f)) + 'deg)';
    q('#sheet .book>div:nth-child(2)').style.filter = 'brightness(' + (.41 + .59 * f) + ')';
  }
  if (i === 5) {
    qa('#sheet em').forEach((e, n) => e.style.transform = 'scaleY(' + (.75 + .45 * sin(7 * t + n)) + ')');
  }
  if (i === 0) pose(q('#sheet .result'), smoothRange(t, .55, .84), 0, 0);
  if (i === 2 || i === 1 || i === 3 || i === 0) {
    qa('#sheet .table>*,#sheet .commits>div,#sheet .mc').forEach((e, n) => {
      const k = out(t, .49 + .04 * n, .8 + .04 * n);
      pose(e, k, 0, (1 - k) * 8);
    });
  }
  if (i === 1) q('#sheet .trace').style.strokeDashoffset = -125 * lim((t - .25) * .88);
  if (i === 4 && !reduced) q('#sheet .caret').style.opacity = sin(t * 10) > 0 ? 1 : 0;
  if (i === 6) {
    qa('#sheet .issue').forEach((e, n) => {
      const k = out(t, .33 + .18 * n, .95 + .18 * n);
      pose(e, k, 0, (1 - k) * 27);
    });
  }
  if (i === 7) pose(q('#sheet .browserhero'), out(t, .37, .92), 0, 0, .87 + .13 * out(t, .39, 1.42));
}

function step(t) {
  const dt = lim(t - last, 0, .11);
  now = last = t;
  if (hover !== -1 && now - enteredAt > .31 && !dialog && now - chosenAt > .46) feature(hover);
  const age = reduced ? 10 : now;
  if (!dialog || now - dialog.start < .52 || dialog.closing !== null || reduced) {
    sceneTime += dt;
    const f = reduced ? 1 : 1 - exp(-dt * 5);
    dragX = mix(dragX, reduced ? 0 : mouseX, f);
    dragY = mix(dragY, reduced ? 0 : mouseY, f);
    const a = out(age, 0, .72), b = out(age, .14, .83);
    pose(q('.stage'), norm(age, 0, .33), -77 * (1 - a), -12 * (1 - a), .89 + .11 * a);
    q('.stage').style.clipPath = age > .78
      ? 'none'
      : 'inset(0 ' + (100 - 100 * out(age, 0, .8)) + '% 0 0 round 23px)';
    pose(q('.bar'), b, 0, (1 - b) * 35);
    drawHead(now);
    for (const el of cards) drawCard(el, t, age, dt);
  }
  if (dialog) drawInfo();
}
function browse(dir) {
  over(-1);
  let i = selected;
  for (let j = 0; j < 9; j++) {
    i = (i + dir + 9) % 9;
    if (cards[i].visible) {
      feature(i, dir);
      break;
    }
  }
}
