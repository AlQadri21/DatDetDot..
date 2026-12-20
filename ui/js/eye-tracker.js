"use strict";
/* ══ Eye tracker ═══════════════════════════════════════════
   Komponen "Eye tracker" dari Bencho (MIT — bencho.dev/licence),
   diporting dari EyeTracker.tsx ke vanilla JS karena project
   ini tidak memakai React. Logika, angka, dan komentarnya
   dipertahankan; yang berubah hanya cara render-nya (DOM
   langsung, bukan JSX/state).

   A ball with two eyes that watches your cursor, wherever it is
   on the page.

   ── THE EYES ARE ON THE BALL, NOT IN FRONT OF IT ───────────
   The easy version slides two shapes toward the pointer, and it
   reads as stickers on a disc. Here each eye is a point on the
   sphere's surface: looking left turns the ball, so an eye
   travels along the curve, and the one heading for the rim
   moves less and narrows as it turns away from you while the
   other swings wide. That foreshortening is the whole trick —
   it is what makes a flat circle read as something round.

   One turn (yaw and pitch) is the state, sprung toward where
   the pointer is; both eyes are read off it, so they can never
   disagree. It relaxes back to facing you when the pointer
   leaves the window, and it blinks on its own now and then.

   Written straight to the DOM every frame, never through state:
   a pointer move is not a render. */

/* ── inlined from lab/spring ──────────────────────── */
/* ── one spring, for everything that settles ───────────────
   Frames, not milliseconds. `dt` is expressed in sixtieths of
   a second and the damping is RAISED to it rather than
   multiplied by it, so a dropped frame decays the same amount
   of energy as the two frames it replaced. Multiplying is the
   version that makes a spring behave differently on a busy
   page, which is the hardest kind of bug to see. */

/* Read once, the way the wheel and the pill nav do. A
   preference, not a live input. */
function eytStillness() {
  return typeof window !== "undefined" &&
    !!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
}

var EYT_R = 50; /* the ball's radius, in the 100-unit viewBox */

/* ── the eyes: a style, and where they rest ─────────────────
   Every style is two rounded rectangles, the same size as each
   other — the difference between styles is only their width,
   height and corner — so they all ride the same sphere and
   blink the same way. Any difference in SIZE between the two is
   depth, worked out from the turn, never drawn in.

   The face goes where you are: straight on, centred and level
   when you are on top of it, and it comes back to centre when
   the pointer leaves the window. */
var EYT_STYLES = {
  Slant: { w: 9, h: 15, r: 4.5 },
  Dots: { w: 11, h: 11, r: 5.5 },
  Squares: { w: 12, h: 12, r: 3.5 }
};
/* half the gap between the eyes, as a fraction of the radius */
var EYT_GAP = 0.19;
/* how far a look to a corner tilts the pair, in degrees at the
   rim — a glance up and right leans them back, like the logo */
var EYT_TILT = 64;

function eytClamp(v, a, b) { return Math.min(b, Math.max(a, v)); }

/* ── it talks back when you poke it ─────────────────────────
   A press on the toy (never on the mark) opens a little chat
   bubble off its lower right — the pet's bubble, same shape and
   tints — types one short line into it a letter at a time,
   holds it to be read, and folds it away. Never the same line
   twice running. */
var EYT_LINES = [
  "Hei, aku lihat kamu.",
  "Boop.",
  "Geli, tau.",
  "Halo!",
  "Jangan dicolek terus.",
  "Aku lagi ngawasin kamu.",
  "Lagi? Ya sudah.",
  "Ketemu juga."
];
var EYT_TINTS = ["#3b5bff", "#179c52", "#e0307f"];
var EYT_KEY_MS = 38;
var EYT_HOLD_MS = 1500;

/* ── the body, in three shapes ──────────────────────────────
   The eyes are worked out on a sphere whatever the body is, so
   the turn reads the same on all three; the body is only the
   outline they are clipped to. The cube is a soft square, the
   pill lies on its side — both keep the eyes' resting spot
   inside them. */
var EYT_SHAPES = {
  Ball: "M50 0 A50 50 0 1 1 49.99 0 Z",
  /* a smaller circle, the same area as the hexagon, for the mark
     that changes between the two */
  Circle: "M50 7 A43 43 0 1 1 49.99 7 Z",
  Cube: "M30 6 H70 A24 24 0 0 1 94 30 V70 A24 24 0 0 1 70 94 H30 A24 24 0 0 1 6 70 V30 A24 24 0 0 1 30 6 Z",
  Pill: "M34 17 H66 A33 33 0 0 1 66 83 H34 A33 33 0 0 1 34 17 Z",
  /* six sides with softened corners: stood on a point, and lying
     on a flat side */
  Hexagon: "M59.53 8.50 L81.18 21.00 Q90.70 26.50 90.70 37.50 L90.70 62.50 Q90.70 73.50 81.18 79.00 L59.53 91.50 Q50.00 97.00 40.47 91.50 L18.82 79.00 Q9.30 73.50 9.30 62.50 L9.30 37.50 Q9.30 26.50 18.82 21.00 L40.47 8.50 Q50.00 3.00 59.53 8.50 Z",
  "Hex flat": "M91.50 59.53 L79.00 81.18 Q73.50 90.70 62.50 90.70 L37.50 90.70 Q26.50 90.70 21.00 81.18 L8.50 59.53 Q3.00 50.00 8.50 40.47 L21.00 18.82 Q26.50 9.30 37.50 9.30 L62.50 9.30 Q73.50 9.30 79.00 18.82 L91.50 40.47 Q97.00 50.00 91.50 59.53 Z"
};

/* ── morphing between shapes ────────────────────────────────
   The shapes are written as different kinds of path — arcs for
   the ball and the pill, lines and curves for the hexagon — so
   they cannot be tweened as they are. Each is read instead as
   its distance from the centre at a set of evenly spaced angles
   (they are all star-shaped about the centre, so a ray from the
   middle crosses each edge once), and a morph is those distances
   eased from one set to the other and drawn back out as a path.
   Measured once per shape, off the browser's own hit-testing,
   and kept. */
var EYT_RAYS = 120;
var eytRadii = new Map();

function eytMeasure(shape) {
  var hit = eytRadii.get(shape);
  if (hit) return hit;
  var ns = "http://www.w3.org/2000/svg";
  var svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 100 100");
  svg.style.cssText = "position:absolute;width:0;height:0;overflow:hidden";
  var path = document.createElementNS(ns, "path");
  path.setAttribute("d", EYT_SHAPES[shape] || EYT_SHAPES.Ball);
  svg.appendChild(path);
  document.body.appendChild(svg);
  var pt = svg.createSVGPoint();
  var out = [];
  for (var i = 0; i < EYT_RAYS; i++) {
    var a = (i / EYT_RAYS) * Math.PI * 2 - Math.PI / 2;
    var lo = 0, hi = 60;
    for (var k = 0; k < 16; k++) {
      var mid = (lo + hi) / 2;
      pt.x = 50 + Math.cos(a) * mid;
      pt.y = 50 + Math.sin(a) * mid;
      if (path.isPointInFill(pt)) lo = mid; else hi = mid;
    }
    out.push(lo);
  }
  svg.remove();
  eytRadii.set(shape, out);
  return out;
}

function eytOutline(r) {
  var d = "";
  r.forEach(function (v, i) {
    var a = (i / r.length) * Math.PI * 2 - Math.PI / 2;
    d += (i ? "L" : "M") + (50 + Math.cos(a) * v).toFixed(2) + " " + (50 + Math.sin(a) * v).toFixed(2);
  });
  return d + "Z";
}

var eytSeq = 0;

/* EyeTracker.mount(el, opts) — opts mengikuti props aslinya:
   follow (0..100), bounce (0..100), size (px), shape, eyes,
   eyeScale, eyeWidth, eyeRound, eyeHeight, idle, within.
   Mengembalikan { setShape(shape), destroy() }. */
window.EyeTracker = {
  mount: function (host, opts) {
    opts = opts || {};
    var follow = opts.follow != null ? opts.follow : 60;
    var bounce = opts.bounce != null ? opts.bounce : 30;
    var size = opts.size != null ? opts.size : 100;
    var shape = opts.shape || "Cube";
    var look = opts.eyes || "Slant";
    /* the eyes' size against the body; a small mark wants them
       bigger than a big one does to read at all */
    var eyeScale = opts.eyeScale != null ? opts.eyeScale : 1;
    /* the eyes' width on its own, for a thinner or fuller stroke */
    var eyeWidth = opts.eyeWidth != null ? opts.eyeWidth : 1;
    /* how round the eyes' corners are, 1 fully round; below 1 they
       start to square off */
    var eyeRound = opts.eyeRound != null ? opts.eyeRound : 1;
    /* the eyes' height on its own */
    var eyeHeight = opts.eyeHeight != null ? opts.eyeHeight : 1;
    /* a mark rather than a toy: it ignores the pointer, looks
       straight ahead, glances somewhere every five seconds and
       blinks every two */
    var idle = !!opts.idle;
    /* the box it watches inside, as a selector; left unset it is the
       card, stage or board it sits in */
    var within = opts.within;

    var still = eytStillness();
    var base = EYT_STYLES[look] || EYT_STYLES.Slant;
    var eye = {
      w: base.w * eyeScale * eyeWidth,
      h: base.h * eyeScale * eyeHeight,
      r: base.r * eyeScale * eyeWidth * eyeRound
    };
    var s = eytClamp(size, 16, 180);
    var clip = "eyt-clip-" + (++eytSeq);

    var box = document.createElement("div");
    box.className = "eyt";
    box.style.setProperty("--eyt-size", s + "px");
    box.setAttribute("role", "img");
    box.setAttribute("aria-label", "A ball with two eyes that follows the cursor");
    box.innerHTML =
      '<svg class="eyt-ball" viewBox="0 0 100 100"' + (idle ? "" : ' data-poke="true"') + ">" +
        "<defs><clipPath id=\"" + clip + '"><path class="eyt-clip-path" d="' +
          (EYT_SHAPES[shape] || EYT_SHAPES.Ball) + '"/></clipPath></defs>' +
        '<path class="eyt-body" d="' + (EYT_SHAPES[shape] || EYT_SHAPES.Ball) + '"/>' +
        '<g clip-path="url(#' + clip + ')">' +
          [0, 1].map(function () {
            return '<g class="eyt-eye-g"><rect class="eyt-eye" x="' + (-eye.w / 2) +
              '" y="' + (-eye.h / 2) + '" width="' + eye.w + '" height="' + eye.h +
              '" rx="' + eye.r + '"/></g>';
          }).join("") +
        "</g>" +
      "</svg>" +
      (idle ? "" :
        '<span class="eyt-say" aria-live="polite"><span class="eyt-say-text"></span>' +
        '<span class="eyt-caret"></span></span>');
    host.appendChild(box);

    var ball = box.querySelector(".eyt-ball");
    var bodyEl = box.querySelector(".eyt-body");
    var clipEl = box.querySelector(".eyt-clip-path");
    var eyeGs = Array.prototype.slice.call(box.querySelectorAll(".eyt-eye-g"));
    var say = box.querySelector(".eyt-say");
    var sayText = box.querySelector(".eyt-say-text");

    /* ── it talks back when you poke it ── */
    var turn = 0, lastLine = -1;
    function poke() {
      if (idle) return;
      var mine = ++turn;
      var pool = EYT_LINES.map(function (_, i) { return i; })
        .filter(function (i) { return i !== lastLine; });
      var i = pool[Math.floor(Math.random() * pool.length)];
      lastLine = i;
      var line = EYT_LINES[i];
      var wait = function (ms) { return new Promise(function (r) { setTimeout(r, ms); }); };
      say.style.setProperty("--tint", EYT_TINTS[Math.floor(Math.random() * EYT_TINTS.length)]);
      sayText.textContent = "";
      say.setAttribute("data-on", "true");
      (async function () {
        for (var k = 1; k <= line.length; k++) {
          await wait(EYT_KEY_MS + Math.random() * 30);
          if (mine !== turn) return;
          sayText.textContent = line.slice(0, k);
        }
        await wait(EYT_HOLD_MS);
        if (mine !== turn) return;
        say.removeAttribute("data-on");
      })();
    }
    if (!idle) ball.addEventListener("click", poke);

    /* where the face is on the ball (fractions of the radius),
       its speed, and where it is heading — one spring on a point,
       read as a turn when the eyes are drawn */
    var t = { x: 0, y: 0, vx: 0, vy: 0, tx: 0, ty: 0 };
    var raf = 0, prev = 0, blink = 0;
    var nextBlink = performance.now() + 2200;

    function draw(now) {
      /* a blink is 160ms down and up, as a squash on each eye */
      var lid = 1;
      if (now > nextBlink) {
        blink = now;
        nextBlink = now + (idle ? 2000 : 2600 + Math.random() * 3200);
      }
      var since = now - blink;
      if (since < 160) lid = 1 - 0.9 * Math.sin((since / 160) * Math.PI);

      /* the turn that brings the front of the ball to the face's
         spot: yaw about the vertical, pitch about the horizontal */
      var as = function (v) { return Math.asin(eytClamp(v, -0.92, 0.92)); };
      var yaw = as(t.x);
      var pitch = -as(t.y);
      var cy = Math.cos(yaw), sy = Math.sin(yaw);
      var cp = Math.cos(pitch), sp = Math.sin(pitch);
      /* the pair leans with a diagonal look and stands level on
         the axes: up-right and down-left lean one way, the other
         two the other, nothing straight on */
      var tilt = EYT_TILT * t.x * t.y;
      /* bigger eyes stand a little further apart */
      var g0 = EYT_GAP * Math.max(1, eyeScale * 0.8);

      [-g0, g0].forEach(function (x0, i) {
        var g = eyeGs[i];
        if (!g) return;
        /* the eye as a point on the unit sphere, either side of
           the front, turned with the ball */
        var z0 = Math.sqrt(1 - x0 * x0);
        var x1 = x0 * cy + z0 * sy;
        var z1 = -x0 * sy + z0 * cy;
        var y2 = -z1 * sp;
        var z2 = z1 * cp;
        /* depth: the eye nearer the rim is further from you, so it
           is smaller all over and narrower still across the turn */
        var near = eytClamp(z2, 0, 1);
        var k = 0.45 + 0.55 * near;
        var sx = k * (0.7 + 0.3 * near);
        /* ── the size is written as a size, never as a scale ──
           A scale stretches the corner with the shape: an eye
           narrowed for depth or squashed by a blink had elliptical
           corners, rounder on one side than the other. Writing the
           width and height directly keeps every corner the same
           radius, clamped so it never exceeds half a side. */
        var w = eye.w * sx;
        var h = Math.max(0.6, eye.h * k * lid);
        var rect = g.firstElementChild;
        if (rect) {
          rect.setAttribute("x", (-w / 2).toFixed(2));
          rect.setAttribute("y", (-h / 2).toFixed(2));
          rect.setAttribute("width", w.toFixed(2));
          rect.setAttribute("height", h.toFixed(2));
          rect.setAttribute("rx", Math.min(eye.r, w / 2, h / 2).toFixed(2));
        }
        g.setAttribute("transform",
          "translate(" + (50 + x1 * EYT_R).toFixed(2) + " " + (50 + y2 * EYT_R).toFixed(2) +
          ") rotate(" + tilt.toFixed(2) + ")");
        g.style.opacity = z2 < 0.05 ? "0" : "1";
      });
    }

    /* ── it only runs while it can be seen ───────────────────
       Off screen or in a background tab the loop stops; it starts
       again the moment the ball comes back into view */
    var seen = true;
    function tick(now) {
      if (!seen || document.hidden) { raf = 0; prev = 0; return; }
      var dt = prev ? Math.min(2.5, (now - prev) / 16.67) : 1;
      prev = now;
      if (still) {
        t.x = t.tx;
        t.y = t.ty;
      } else {
        /* one spring for both axes; Bounce loosens the damping */
        var k = 0.06;
        var d = 0.34 - (eytClamp(bounce, 0, 100) / 100) * 0.22;
        t.vx += ((t.tx - t.x) * k - t.vx * d) * dt;
        t.vy += ((t.ty - t.y) * k - t.vy * d) * dt;
        t.x += t.vx * dt;
        t.y += t.vy * dt;
      }
      draw(now);
      raf = requestAnimationFrame(tick);
    }
    raf = requestAnimationFrame(tick);
    function resume() { if (!raf && seen && !document.hidden) raf = requestAnimationFrame(tick); }
    var io = null;
    if (window.IntersectionObserver) {
      io = new IntersectionObserver(function (entries) {
        seen = entries[0].isIntersecting; resume();
      });
      io.observe(box);
    }
    document.addEventListener("visibilitychange", resume);

    /* ── the face goes where you are ──────────────────────────
       A spot out along the pointer's direction, further the
       further away you are — so on top of it the face is dead
       centre, and off in a corner it is out by that corner's
       rim, turned, one eye smaller and the pair leaning. */
    /* ── only while you are in its card ─────────────────────
       It watches the pointer while the pointer is inside the
       card, stage or board it sits in, and faces front again the
       moment you leave — a wall of these all turning after a
       cursor crossing the page read as noise. The reach is
       measured against that card, so the eyes arrive at the rim
       as you arrive at its edge. */
    var frame = box.closest(within || ".bench-card, .dtl-block, .board, .sf-thumb") || box;
    function aim(e) {
      var f = frame.getBoundingClientRect();
      if (e.clientX < f.left || e.clientX > f.right || e.clientY < f.top || e.clientY > f.bottom) {
        t.tx = 0;
        t.ty = 0;
        return;
      }
      var r = box.getBoundingClientRect();
      var dx = e.clientX - (r.left + r.width / 2);
      var dy = e.clientY - (r.top + r.height / 2);
      var d = Math.hypot(dx, dy) || 1;
      var reach = Math.max(60, Math.min(f.width, f.height) * 0.28);
      var far = Math.min(0.85, Math.tanh(d / reach) * (eytClamp(follow, 0, 100) / 100) * 1.5);
      t.tx = (dx / d) * far;
      t.ty = (dy / d) * far;
    }
    function rest() { t.tx = 0; t.ty = 0; }

    var glance = 0;
    if (idle) {
      /* ── idle: straight ahead, and now and then a glance ──────
         Every 5 seconds it looks off in a random direction,
         holds it for a moment, and comes back to centre. */
      var lookAround = function () {
        var a = Math.random() * Math.PI * 2;
        var far = 0.45 + Math.random() * 0.25;
        t.tx = Math.cos(a) * far;
        t.ty = Math.sin(a) * far;
        glance = window.setTimeout(function () {
          rest();
          glance = window.setTimeout(lookAround, 5000 - 900);
        }, 900);
      };
      glance = window.setTimeout(lookAround, 5000);
    } else {
      window.addEventListener("pointermove", aim, { passive: true });
      document.documentElement.addEventListener("pointerleave", rest);
    }

    /* ── a change of shape is a morph, not a swap ─────────────
       The first shape is drawn from its own path; every change
       after that eases the outline across in about half a second,
       with a little overshoot so it lands. Both the body and the
       clip the eyes sit in are written each frame. */
    var shown = null, fromShape = shape, morphRaf = 0;
    function setShape(next) {
      if (fromShape === next) return;
      var start = shown || eytMeasure(fromShape);
      var end = eytMeasure(next);
      fromShape = next;
      if (still) {
        shown = end;
        var d0 = eytOutline(end);
        bodyEl.setAttribute("d", d0);
        clipEl.setAttribute("d", d0);
        return;
      }
      var t0 = performance.now();
      var ms = 520;
      cancelAnimationFrame(morphRaf);
      var step = function (now) {
        var u = Math.min(1, (now - t0) / ms);
        /* ease out with a touch of overshoot */
        var c = 1.3;
        var e = 1 + (c + 1) * Math.pow(u - 1, 3) + c * Math.pow(u - 1, 2);
        var r = start.map(function (a, i) { return a + (end[i] - a) * e; });
        shown = r;
        var d = eytOutline(r);
        bodyEl.setAttribute("d", d);
        clipEl.setAttribute("d", d);
        if (u < 1) morphRaf = requestAnimationFrame(step);
      };
      morphRaf = requestAnimationFrame(step);
    }

    return {
      setShape: setShape,
      destroy: function () {
        turn++;
        cancelAnimationFrame(raf);
        cancelAnimationFrame(morphRaf);
        if (io) io.disconnect();
        document.removeEventListener("visibilitychange", resume);
        window.removeEventListener("pointermove", aim);
        document.documentElement.removeEventListener("pointerleave", rest);
        window.clearTimeout(glance);
        box.remove();
      }
    };
  }
};
