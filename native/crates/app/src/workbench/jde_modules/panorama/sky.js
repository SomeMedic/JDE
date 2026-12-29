function seeded(i) {
  let k = 379 + i * 8032;
  return () => ((k = Math.imul(1664525, k) + 1013904223 >>> 0) / 4294967296);
}

function scene(i) {
  const defs = '<defs>' +
    [
      ['silver', '#fffcef', '#acc5d9', '#30436a'],
      ['gold', '#fff5bd', '#d79542', '#6d3620'],
      ['body', '#fff', '#c2d1e9', '#50618b'],
      ['black', '#818daa', '#243558', '#0b1028'],
      ['glass', '#80e9ff', '#184d83', '#061025'],
      ['trail', '#ffb342', '#fffce4', '#ff6639'],
      ['char', '#49637e', '#181e36', '#040919'],
    ].map(([name, a, b, c]) =>
      '<linearGradient id="' + name + '" x1="0%" y1="0%" x2="0%" y2="100%"><stop stop-color="' + a +
      '"/><stop offset=".55" stop-color="' + b + '"/><stop offset="1" stop-color="' + c + '"/></linearGradient>'
    ).join('') +
    '<pattern id="panel" width="7" height="5" patternUnits="userSpaceOnUse"><rect width="7" height="5" fill="#18325e"/><path d="M7 0H0V5" stroke="#98cafa" fill="none" stroke-width=".85"/></pattern></defs>';
  let art = '';
  const satpanel = (x, y, w, h) =>
    '<rect x="' + x + '" y="' + y + '" width="' + w + '" height="' + h +
    '" rx=".5" fill="url(#panel)" stroke="#b9d6fc" stroke-width=".85"/>';
  const dish =
    '<g transform="rotate(22)"><path d="M-12 9L-5 30H5L12 9" fill="url(#gold)"/><path d="M-37 0Q0 59 37 0" fill="url(#silver)"/><ellipse rx="37" ry="10" fill="url(#body)" stroke="#ebf5ff"/><ellipse rx="28" ry="7" fill="#48536e" opacity=".23"/><path d="M-28 0L0 -27L28 0M0-27V8" fill="none" stroke="#afbdca" stroke-width="1.2"/><path d="M-2 -28H2V-21H-2Z" fill="url(#gold)"/><circle cy="-29" r="1.7" fill="#fff"/></g>';
  if (i === 0) {
    art =
      '<g transform="translate(318 80) rotate(-54) scale(.89)"><g class="float"><path d="M-90 26 H89 M-83 26L-14 34H14L83 26M-89 29H-40V24" fill="none" stroke="#8aa8b7" stroke-width="1"/><path d="M-92 21h9v11h-9zM42 21h33v10H42zM-15 20h32v15h-32z" fill="url(#gold)"/><path d="M-11 35L-54 89M5 37L33 96M-4 38L-6 106" stroke="#f3d08a" stroke-width=".9"/><rect x="-6" y="34" width="14" height="9" fill="url(#black)"/><g transform="translate(0,-2) rotate(-22) scale(1.04)">' +
      dish + '</g><circle cx="90" cy="26" r="2" fill="#fff"/></g></g>';
  }
  if (i === 1) {
    art =
      '<g transform="translate(325 79) rotate(-31) scale(1.1)"><g class="float"><path d="M-21 20L-48 48M-8 21L-17 49M16 21L43 49M-21 23L-44 42L-18 34M19 24L40 44L16 34" stroke="#ffc678" stroke-width="1.5" fill="none"/><path d="M-55 49h15M36 49h15M-23 49h13" stroke="#fff1c9" stroke-width="2"/><path d="M-31 -2L31 -2V20L20 32H-24L-31 23Z" fill="url(#gold)"/><path d="M-29 1L-5 3L-15 30L-27 23ZM1 2L27 3V18L9 30Z" fill="#ffdf84" opacity=".66"/><path d="M-35 -1h70v6h-70zM-10 28H10L17 43H-17Z" fill="url(#black)"/><path d="M-26 -2V-20L-15 -25L-14 -38L12 -39L21 -27L27 -24V-2Z" fill="url(#silver)"/><path d="M-18 -28L-10 -33V-18Z M14 -32L21 -26L14 -19Z" fill="#131b2c"/><path d="M-11 -16L13 -15V-2H-11Z" fill="url(#char)"/><path d="M3 -35V-56 M-30 -13V-42" stroke="#ddc8c2" stroke-width="1.1"/><ellipse cy="-56" cx="2" rx="10" ry="4" transform="rotate(17 2 -56)" fill="url(#silver)"/><path d="M-20 2L-14 32M-13 2L-7 32M-20 9H-12M-18 15H-10M-16 22H-9" fill="none" stroke="#faf2cb" stroke-width=".9"/></g></g>';
  }
  if (i === 3) {
    art =
      '<g transform="translate(338 101) rotate(-28) scale(.97)"><g class="float"><path d="M10 -70V70" stroke="#ddc9a2" stroke-width="4"/>' +
      satpanel(-24, -77, 70, 40) + satpanel(-24, 37, 70, 40) +
      '<rect x="3" y="-79" width="4" height="44" fill="#d6aa6c"/><rect x="3" y="35" width="4" height="44" fill="#d6aa6c"/><rect x="-55" y="-23" width="66" height="46" fill="url(#silver)"/><rect x="-27" y="-23" width="5" height="46" fill="url(#black)"/><rect x="1" y="-28" width="52" height="56" rx="5" fill="url(#gold)"/><rect x="4" y="-26" width="36" height="52" fill="url(#silver)"/><ellipse cx="53" rx="10" ry="27" fill="url(#black)"/><ellipse cx="-55" rx="10" ry="23" stroke="#e3e8fa" stroke-width="2" fill="url(#char)"/><ellipse cx="-55" rx="7" ry="18" stroke="#7588b2" fill="url(#glass)"/><path d="M-52 -21L-64 -41" stroke="#ece7d6" stroke-width="3"/><ellipse cx="-67" cy="-42" rx="22" ry="5" fill="url(#body)" transform="rotate(16 -67 -42)"/><path d="M17 -28V-49M17 28V49" fill="none" stroke="#fbd67f" stroke-width="2"/><rect x="14" y="-23" width="4" height="46" fill="url(#black)"/><rect x="37" y="-28" width="3" height="56" fill="url(#body)"/></g></g>';
  }
  if (i === 4) {
    art =
      '<g transform="translate(356 115)"><path d="M-4 -9L-21 40H21L5 -10Z M-26 37H26V45H-26Z" fill="#1b202f" stroke="#1b1a2c" stroke-width="1.3"/><path d="M0 0L-12 33L7 22L-5 13L1 7 M-9 27L10 33" stroke="#886671" fill="none"/><g class="beam"><g transform="rotate(-70) translate(0 -30) scale(1.4)">' +
      dish + '</g></g><g transform="translate(-94,12) rotate(-57) scale(.44)">' + dish +
      '</g><path d="M-96 40V14" stroke="#25223b" stroke-width="5"/></g>';
  }
  if (i === 5) {
    art =
      '<g transform="translate(341 93) rotate(31) scale(.88)"><g class="shuttle"><path d="M-20 44L-12 154L-4 54L1 166L10 51L18 146L21 40Z" fill="url(#trail)" opacity=".94"/><path d="M-14 46L-11 104L-7 46M10 46L16 113L19 46" stroke="#ffe39d" fill="#fff"/><path d="M-11 -23Q-11 -53 0 -68 Q11 -53 11 -23L16 14L46 36V42H-46V36L-16 11Z" stroke="#192740" stroke-width="4" fill="url(#body)" stroke-linejoin="round"/><path d="M-11 -33L-8 42H9L11 -34" fill="url(#silver)"/><path d="M-9 -29L-1 -34L-1 -27L-7 -22ZM1 -34L9 -29L7 -22L1 -27Z M-19 38H-7V48H-21Z M7 38H19L21 48H7Z" fill="#0e1e2f"/><path d="M0 9L4 49H-4Z" fill="#25344c"/><path d="M-32 35h11M21 35h11" stroke="#52688e" stroke-width="2"/><path d="M-8 -17H9M-8 -1H9M-8 6H9M0 -17V5" stroke="#48658a" stroke-width=".7"/></g></g>';
  }
  if (i === 6) {
    art =
      '<g transform="translate(339 55)"><path d="M-188 151L-92 110L-60 97L-38 94L0 81L16 86L49 105L75 101L163 124V156Z" fill="#272033"/><path d="M-114 117L-44 94L-4 81L20 89L51 107L24 102L-11 95Z" fill="#736074"/><path d="M-30 96L-2 82L12 86L41 104L4 91Z" fill="#ecd19b"/><path d="M0 85L0 -9" stroke="#ffdaa0" stroke-width="2.35"/><circle cy="-9" r="3" fill="#ffe183"/><g class="flag"><path d="M1 -6C24 -19 35 9 57 -3L57 29C28 41 25 15 1 27Z" fill="url(#gold)"/><path d="M12 2L22 2L12 13L3 13ZM26 2L34 3L18 21L9 20ZM35 7L35 16L28 24L23 19Z" fill="#fff" transform="translate(7 0)"/></g></g>';
  }
  if (i === 7) {
    art += '<g transform="translate(365 81) rotate(25) scale(.72)" class="flypath"><g class="float">' +
      satpanel(-75, -15, 54, 30) + satpanel(21, -15, 54, 30) +
      '<path d="M-24 0H24" stroke="#f2cd76" stroke-width="4"/><rect x="-18" y="-13" width="36" height="29" rx="4" fill="url(#gold)"/><path d="M0 16V25" stroke="#ffd686" stroke-width="3"/><ellipse cy="23" rx="23" ry="6" fill="url(#silver)"/><path d="M0 23L-2 43L18 21" stroke="#bfe5f2" fill="none" stroke-width=".9"/></g></g>';
  }
  if (i === 8) {
    art =
      '<g transform="translate(536 84) rotate(47) scale(.62)"><g class="float"><path d="M-86 28H48M0 20V84" stroke="#fff" stroke-width="2"/><rect x="-16" y="15" width="32" height="42" fill="url(#gold)"/><rect x="-7" y="53" width="22" height="18" fill="url(#body)"/><g transform="rotate(-22)">' +
      dish + '</g></g></g>';
  }

  const anchor =
    [[318, 80], [325, 79], [358, 104], [338, 101], [356, 115], [341, 93], [339, 55], [365, 81], [536, 84]][i];
  return '<svg xmlns="http://www.w3.org/2000/svg" width="768" height="768" viewBox="' + (anchor[0] - 128) +
    ' ' + (anchor[1] - 128) + ' 256 256">' + defs + art + '</svg>';
}
// The banner has a fixed camera. Depth is measured relative to the stars.
const tau = Math.PI * 2, { cos, sin, exp } = Math;
const lim = (n, l = 0, h = 1) => Math.min(h, Math.max(l, n)), mix = (a, b, t) => a + (b - a) * t;
const norm = (t, a, b) => lim((t - a) / (b - a)),
  smooth = (x) => x * x * (3 - 2 * x),
  ease = (x) => 1 - (1 - x) ** 4,
  inout = (x) => x < .5 ? 8 * x ** 4 : 1 - 8 * (1 - x) ** 4;
const smoothRange = (t, a, b) => smooth(norm(t, a, b)), out = (t, a, b) => ease(norm(t, a, b));
const skyImgs = [],
  planets = [],
  ships = [],
  rand = seeded(16),
  stars = Array.from(
    { length: 490 },
    (_, n) => ({
      x: rand() * 1120 - 60,
      y: rand() * 227 - 15,
      z: rand() ** 2 + .08,
      s: .12 + .93 * rand() ** 4,
      p: rand() * tau,
      n,
    }),
  );
const orbitParams = [
  [813, 243, 173],
  [799, 308, 220],
  [749, 96, 64],
  [880, 267, 155],
  [665, 49, 34],
  [873, 338, 221],
  [858, 44, 49],
  [852, 526, 451],
  [754, 96, 78],
];
const loadImg = async (src, a, i) => {
  if (!src) return;
  const img = new Image();
  img.src = src;
  try {
    await img.decode();
    a[i] = img;
  } catch { /* Keep the catalog usable if WebKit cannot decode a layer. */ }
};
async function prepareArt() {
  await Promise.all(items.flatMap((d, i) => [
    loadImg(d.sky, skyImgs, i),
    loadImg(d.planet, planets, i),
    loadImg(i !== 2 ? 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(scene(i)) : '', ships, i),
  ]));
}
function glow(g, x, y, r, c, a = 1) {
  const col = g.createRadialGradient(x, y, 0, x, y, r);
  col.addColorStop(0, c);
  col.addColorStop(1, c.slice(0, 7) + '00');
  g.save();
  g.globalAlpha *= a;
  g.globalCompositeOperation = 'lighter';
  g.fillStyle = col;
  g.fillRect(x - r, y - r, 2 * r, 2 * r);
  g.restore();
}
function glint(g, x, y, r, hue, opacity) {
  if (opacity <= 0) return;
  g.save();
  g.globalAlpha *= opacity;
  glow(g, x, y, r * 3.3, hue, .34);
  g.translate(x, y);
  g.fillStyle = '#fff';
  g.beginPath();
  g.moveTo(0, -r);
  for (let i = 0; i < 4; i++) {
    g.quadraticCurveTo(.065 * r, -.065 * r, r, 0);
    g.rotate(tau / 4);
  }
  g.fill();
  g.restore();
}
function paintStars(c, t, k, shift, warp) {
  c.save();
  c.fillStyle = '#fff';
  for (const s of stars) {
    const phase = s.p + t * (1.2 + s.z);
    const x = ((s.x + 2400 + t * s.z * 2.45 + shift * s.z) % 1200) - 100,
      y = s.y + sin(t * .28 + s.p) * s.z * 3;
    const a = .48 + .22 * sin(phase) + s.z * .23;
    const dx = (x - 657) * warp * .29 * s.z, dy = (y - 98) * warp * .32 * s.z;
    c.globalAlpha = a * lim((x + 50) / 600, .1, 1);
    if (warp > .01) {
      c.strokeStyle = s.n % 5 ? '#f3fbff' : items[k].hue;
      c.lineWidth = s.s * .88;
      c.beginPath();
      c.moveTo(x, y);
      c.lineTo(x + dx, y + dy);
      c.stroke();
    } else {
      c.beginPath();
      c.arc(x, y, s.s, 0, tau);
      c.fill();
    }
    if (s.n % 23 === 0) {
      glint(c, x + dx, y + dy, 2.4 + s.s * 2, items[k].hue, .15 + .82 * Math.pow(.5 + .5 * sin(phase), 5));
    }
  }
  c.restore();
  for (let j = 0; j < 2; j++) {
    const f = ((t + j * 2.47 + .38) % 5.5) / 1.03;
    if (f >= 1) continue;
    const x = 795 - j * 115 - 315 * f, y = 9 + 42 * j + 119 * f;
    c.save();
    c.globalAlpha = .8 * Math.sin(f * Math.PI) ** 2;
    const trail = c.createLinearGradient(x, y, x + 88, y - 34);
    trail.addColorStop(0, '#ffffff');
    trail.addColorStop(1, '#d1ebff00');
    c.strokeStyle = trail;
    c.lineWidth = 1.04;
    c.beginPath();
    c.moveTo(x, y);
    c.lineTo(x + 88, y - 34);
    c.stroke();
    glint(c, x, y, 2.6, items[k].hue, 1);
    c.restore();
  }
}
function moon(c, x, y, r, color) {
  const col = c.createRadialGradient(x - r * .54, y - r * .68, r * .1, x, y, r * 1.16);
  col.addColorStop(0, '#fffdeb');
  col.addColorStop(.2, color);
  col.addColorStop(.7, '#302949');
  col.addColorStop(1, '#15152a');
  c.fillStyle = col;
  c.beginPath();
  c.arc(x, y, r, 0, tau);
  c.fill();
}
function landscape(c, i, t) {
  for (let k = 0; k < 5; k++) {
    c.save();
    c.translate(0, 125 + 18 * k);
    c.beginPath();
    c.moveTo(0, 100);
    for (let x = 0; x <= 1010; x += 4) {
      const a = x + .8 * t * k + 81.2 * k;
      const y = 10 * cos(a * .026) + 5 * cos(a * .058) + 2.4 * sin(a * .154) + 1.7 * cos(a * .345);
      c.lineTo(x, y);
    }
    c.lineTo(1010, 100);
    c.closePath();
    c.fillStyle = (i === 4
      ? ['#a06869', '#744258', '#503451', '#30243d', '#18182f']
      : ['#a37d55', '#734e48', '#4a3745', '#322333', '#231a32'])[k];
    c.fill();
    c.restore();
  }
}
function craft(c, i, x, y, scale, angle, t) {
  if (!ships[i]) return;
  c.save();
  c.translate(x, y);
  c.rotate(angle);
  c.scale(scale, scale);
  if (i === 5) {
    glow(c, -24, 42, 54, '#ff9c28', .58 + .22 * sin(t * 31));
    glow(c, -24, 42, 26, '#fffada', .83);
  }
  if (i === 4 || i === 0) {
    c.save();
    c.rotate(i === 4 ? -.79 : -1.04);
    c.strokeStyle = '#ffe6ca';
    c.lineWidth = 1.17;
    for (let n = 0; n < 3; n++) {
      const p = (t * .54 + n * .15) % 1;
      c.save();
      c.globalAlpha *= .68 * (1 - p) ** 1.2;
      c.beginPath();
      c.arc(0, 0, (i === 4 ? 59 : 37) + p * 120, -2.04, -1.04);
      c.stroke();
      c.restore();
    }
    c.restore();
  }
  c.drawImage(ships[i], -128, -128, 256, 256);
  if (i === 3) glow(c, -47, 25, 26, '#66c8ff', .34 + sin(t * 3) * .25);
  if (i === 5) glint(c, -21, 38, 8, '#f5ab60', .7 + .24 * sin(t * 20));
  if (i === 6) glint(c, 0, -8, 5, '#ffbc67', .66 + .34 * sin(t * 3));
  if (i === 8) glint(c, 12, -12, 5, '#ffcf96', Math.pow(.5 + .5 * cos(t * 3), 5));
  if (i === 1) glow(c, 25, 41, 19, '#ffad54', .35 + .22 * sin(35 * t));
  c.restore();
}
function orbit(c, x, y, r, tilt, f, hue, op = 1) {
  c.save();
  c.translate(x, y);
  c.rotate(tilt);
  c.beginPath();
  c.ellipse(0, 0, r, r * .32, 0, 0, tau);
  c.lineWidth = .55;
  c.strokeStyle = hue + '78';
  c.setLineDash([2.2, 3.2]);
  c.stroke();
  c.setLineDash([]);
  c.beginPath();
  c.ellipse(0, 0, r, r * .32, 0, f - .18, f);
  c.lineWidth = 1;
  c.strokeStyle = hue;
  c.stroke();
  glint(c, cos(f) * r, sin(f) * r * .32, 3.9, hue, op);
  c.restore();
}
function world(c, i, t, entry, leave, dir, initial, parX, parY) {
  const d = items[i], hue = d.hue, data = orbitParams[i], pr = d.radius;
  const dx = entry * dir * (initial ? 77 : 385) - leave * dir * 432;
  const dy = entry * (initial ? 76 : 17) - 22 * leave;
  const x = data[0] + dx + parX * 8 + sin(t * .33) * 4, y = data[1] + dy + parY * 5 + cos(t * .4) * 3;
  const radius = data[2] * (1 + entry * (initial ? .58 : .38) + .3 * leave + .013 * sin(t * .53));
  const ang = (initial ? .38 : .26) * entry * dir - leave * dir * .35 + (i === 8 ? .032 : .056) * sin(t * .48);
  const mover = t * .78 + 3.5;
  const satellite = (n, side) => {
    const a = mover * (n ? -.78 : 1) + n * 1.68, px = cos(a) * (n ? 183 : 212), py = sin(a) * (n ? 51 : 64);
    if ((py > 0) !== side) return;
    const t0 = (i === 8 ? -.31 : -.34) + ang;
    moon(c, x + px * cos(t0) - py * sin(t0), y + px * sin(t0) + py * cos(t0), n ? 3.8 : 6.6, hue);
  };
  if (i === 2 || i === 8) {
    satellite(1, false);
    satellite(0, false);
  }
  c.save();
  c.translate(x, y);
  c.rotate(ang);
  const a = planets[i], f = radius / pr, w = (a?.width || 0) * f, h = (a?.height || 0) * f;
  c.save();
  const atmosphere = c.createRadialGradient(0, 0, radius * .94, 0, 0, radius * 1.36);
  atmosphere.addColorStop(0, hue + '9f');
  atmosphere.addColorStop(.23, hue + '30');
  atmosphere.addColorStop(1, hue + '00');
  c.fillStyle = atmosphere;
  c.globalAlpha *= .68;
  c.beginPath();
  c.arc(0, 0, radius * 1.36, 0, tau);
  c.fill();
  c.restore();
  if (a) c.drawImage(a, -w / 2, -h / 2, w, h);
  const angle = -.51 - (i === 8 || i === 2 ? .05 : .22) + .13 * sin(t * .5);
  const fx = sin(angle) * radius, fy = -cos(angle) * radius;
  glow(c, fx, fy, radius * .42 + 10, hue, .36);
  glow(c, fx, fy, 13, '#ffeec3', .8);
  c.save();
  c.translate(fx, fy);
  c.scale(1.6, .055);
  glow(c, 0, 0, 54, '#fff0b8', .46);
  c.restore();
  c.restore();
  if (i === 2 || i === 8) {
    satellite(1, true);
    satellite(0, true);
  }
  if (i === 4 || i === 6) landscape(c, i, t);
  const move = dx * 1.26 - (initial ? 230 : 46) * entry + parX * 13, rise = dy * 1.4 + parY * 6;
  const phase = sin(t * .74), w0 = cos(t * .58);
  const arc = (x, y, z, v, th) => {
    c.save();
    c.translate(x, y);
    c.rotate(th);
    c.strokeStyle = hue + '7a';
    c.lineWidth = .65;
    c.setLineDash([2, 4]);
    c.beginPath();
    c.ellipse(0, 0, z, v, 0, 0, tau);
    c.stroke();
    c.restore();
  };
  switch (i) {
    case 8: {
      const px = 542 + move + 35 * sin(t * .67), py = 87 + rise - 14 * sin(t * .67) + 8 * w0;
      arc(476 + dx, 5 + dy, 528, 113, -.26);
      craft(c, 8, px, py, .74 + .065 * w0, .18 * phase - .33 * entry, t);
      break;
    }
    case 0:
      craft(c, i, 658 + move + 30 * phase, 73 + rise - 11 * phase, .91, .13 * w0, t);
      break;
    case 1:
      craft(c, i, 665 + move + 24 * phase, 93 + rise - 9 * w0, 1.08, .1 * w0 + .17, t);
      break;
    case 2:
      orbit(c, x, y, 205, -.41 + ang, mover - .45, hue);
      orbit(c, x, y, 257, -.41 + ang, -mover, hue);
      break;
    case 3:
      craft(c, i, 703 + move + 45 * phase, 98 + rise - 5 * phase, .91, .24 * w0, t);
      break;
    case 4:
      craft(c, i, 771 + move, 137 + rise, .99, .085 * phase, t);
      break;
    case 5: {
      const ax = 696 + move + 42 * phase, ay = 97 + rise - 30 * phase;
      c.save();
      c.translate(ax, ay);
      c.rotate(.54 + .09 * w0);
      for (let n = 0; n < 36; n++) {
        const f = (t * 1.37 + n * .032) % 1;
        c.save();
        c.globalAlpha *= .41 * (1 - f);
        c.fillStyle = n % 2 ? '#ffd992' : '#fdf9db';
        c.beginPath();
        c.arc(sin(7.4 * n) * (11 + 23 * f), 39 + f * 141, 1 + f * 10, 0, tau);
        c.fill();
        c.restore();
      }
      c.restore();
      craft(c, i, ax, ay, .98, .09 * w0, t);
      break;
    }
    case 6:
      craft(c, i, 718 + move, 58 + rise, 1.0, 0, t);
      break;
    case 7:
      craft(c, i, 634 + move + 59 * phase, 79 + rise - 24 * phase, 1.06, .2 * w0, t);
      break;
  }
}
function banner(canvas, time, idx, prev, age, dir, initial, px, py, reduced) {
  const c = canvas.getContext('2d'), W = canvas.width, H = canvas.height;
  c.setTransform(W / 1000, 0, 0, H / 192, 0, 0);
  c.fillStyle = '#101528';
  c.fillRect(0, 0, 1000, 192);
  const t = reduced ? 0 : time, frac = reduced ? 1 : norm(age, 0, initial ? 1.45 : 1.13);
  const entry = (1 - frac) ** 3.45, leave = inout(norm(frac, 0, .79));
  const paintBG = (i, amount, n) => {
    c.save();
    c.globalAlpha *= amount;
    if (skyImgs[i]) {
      c.drawImage(skyImgs[i], -82 + sin(t * .18) * 25 + px * 4 + n, -18 + cos(t * .23) * 5 + py * 3, 1164, 229);
    }
    c.restore();
  };
  if (prev !== null && frac < 1) paintBG(prev, 1, -dir * leave * 38);
  paintBG(idx, prev === null ? 1 : smoothRange(frac, 0, .65), entry * dir * 41);
  paintStars(c, t, idx, -95 * dir * leave * entry, initial ? entry : Math.sin(Math.PI * frac) ** 3);
  if (prev !== null && frac < .69) {
    c.save();
    c.globalAlpha = 1 - smoothRange(frac, 0, .55);
    world(c, prev, t, 0, leave, dir, false, px, py);
    c.restore();
  }
  c.save();
  c.globalAlpha = initial ? 1 : smoothRange(frac, .09, .52);
  world(c, idx, t, entry, 0, dir, initial, px, py);
  c.restore();
  if (frac < 1) glow(c, 830 - 420 * frac, 96, 238, items[idx].hue, .29 * sin(frac * Math.PI) ** 3);
}
