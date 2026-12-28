// Diarvox cinematic homepage story: scroll-driven ASCII speaking head + app showcase.
// Beat 1: stippled speaking head emits ASCII voice jets.
// Beat 2: jets bifurcate into Local (offline) and Cloud streams.
// Beat 3: LLM cleanup filters raw speech across a scan gate into clean text.
// Beat 4: speaker labels separate the stream into You / Speaker 1 / Speaker 2 tracks.
// Beat 5: stream curls into a radial ASCII spectrum ring behind the app showcase.

const MAX_S = 29;
const S_MAP = [0, 2.4, 3.8, 6.2, 7.8, 10.6, 12.2, 15.2, 17.0, 20.0, 29.0];
const T_MAP = [0, 0.85, 3.6, 4.45, 7.4, 8.25, 11.4, 12.3, 15.6, 17.6, 20.0];
const TAB_SCROLL_S = [20.8, 23.2, 25.6, 28.0];

const GLYPHS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/+-*';
const CANVAS_FONT =
  '600 12px "JetBrains Mono Variable", "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace';
const LABEL_FONT =
  '600 10.5px "JetBrains Mono Variable", "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace';
const GLYPH_SET = ['@', '#', '%', 'X', '=', '+', '*', ':', '-', '~', '.', '`'];
const RAW_GLYPHS = ['?', '!', '#', '%', '&', '*', '~', '/'];

function clamp(value: number, min: number, max: number): number {
  return value < min ? min : value > max ? max : value;
}

function lerp(start: number, end: number, amount: number): number {
  return start + (end - start) * amount;
}

function smoothstep(edge0: number, edge1: number, value: number): number {
  const t = clamp((value - edge0) / (edge1 - edge0), 0, 1);
  return t * t * (3 - 2 * t);
}

function mapStoryTime(s: number): number {
  if (s <= S_MAP[0]!) return T_MAP[0]!;
  for (let i = 0; i < S_MAP.length - 1; i++) {
    if (s <= S_MAP[i + 1]!) {
      const fraction = (s - S_MAP[i]!) / (S_MAP[i + 1]! - S_MAP[i]!);
      return lerp(T_MAP[i]!, T_MAP[i + 1]!, fraction);
    }
  }
  return T_MAP[T_MAP.length - 1]!;
}

// Monotone cubic Hermite interpolation (Fritsch-Carlson) for overshoot-free motion.
function makeTrack(points: Array<[number, number]>): (x: number) => number {
  const count = points.length;
  const xs = points.map((point) => point[0]);
  const ys = points.map((point) => point[1]);
  const slopes = new Float32Array(count - 1);
  const tangents = new Float32Array(count);

  for (let i = 0; i < count - 1; i++) {
    slopes[i] = (ys[i + 1]! - ys[i]!) / Math.max(1e-5, xs[i + 1]! - xs[i]!);
  }

  tangents[0] = 0;
  tangents[count - 1] = 0;
  for (let i = 1; i < count - 1; i++) {
    const previous = slopes[i - 1]!;
    const next = slopes[i]!;
    tangents[i] = previous * next <= 0 ? 0 : (previous + next) * 0.5;
  }

  for (let i = 0; i < count - 1; i++) {
    const slope = slopes[i]!;
    if (Math.abs(slope) < 1e-6) {
      tangents[i] = 0;
      tangents[i + 1] = 0;
      continue;
    }

    const a = tangents[i]! / slope;
    const b = tangents[i + 1]! / slope;
    const magnitude = Math.hypot(a, b);
    if (magnitude > 3) {
      const scale = 3 / magnitude;
      tangents[i] = scale * a * slope;
      tangents[i + 1] = scale * b * slope;
    }
  }

  return (x: number): number => {
    if (x <= xs[0]!) return ys[0]!;
    if (x >= xs[count - 1]!) return ys[count - 1]!;

    let index = 0;
    while (index < count - 2 && x > xs[index + 1]!) index++;

    const span = xs[index + 1]! - xs[index]!;
    const t = (x - xs[index]!) / span;
    const t2 = t * t;
    const t3 = t2 * t;

    return (
      (2 * t3 - 3 * t2 + 1) * ys[index]! +
      (t3 - 2 * t2 + t) * span * tangents[index]! +
      (-2 * t3 + 3 * t2) * ys[index + 1]! +
      (t3 - t2) * span * tangents[index + 1]!
    );
  };
}

const trHeadVis = makeTrack([
  [0.0, 1.0],
  [0.9, 1.0],
  [2.5, 0.35],
  [3.6, 0.0],
  [20.0, 0.0],
]);

const trSplit = makeTrack([
  [0.0, 0.0],
  [0.9, 0.0],
  [3.3, 0.92],
  [5.2, 1.0],
  [7.0, 0.14],
  [8.2, 0.0],
  [20.0, 0.0],
]);

const trCleanup = makeTrack([
  [0.0, 0.0],
  [6.4, 0.0],
  [7.8, 0.95],
  [9.4, 1.0],
  [11.0, 0.25],
  [12.2, 0.0],
  [20.0, 0.0],
]);

const trSpeaker = makeTrack([
  [0.0, 0.0],
  [10.2, 0.0],
  [12.0, 0.94],
  [13.8, 1.0],
  [15.4, 0.25],
  [16.8, 0.0],
  [20.0, 0.0],
]);

const trIris = makeTrack([
  [0.0, 0.0],
  [14.6, 0.0],
  [16.2, 0.72],
  [17.6, 1.0],
  [20.0, 1.0],
]);

interface Atlases {
  ink: HTMLCanvasElement;
  inkMid: HTMLCanvasElement;
  chalk: HTMLCanvasElement;
  chalkMid: HTMLCanvasElement;
  rawInk: HTMLCanvasElement;
  rawChalk: HTMLCanvasElement;
}

interface Engine {
  render(timeSec: number, intro: number, tau: number, darkAmt: number): void;
}

function initAsciiEngine(canvas: HTMLCanvasElement): Engine | null {
  const ctx = canvas.getContext('2d', { alpha: false });
  if (!ctx) return null;

  const headDark = new Image();
  const headLight = new Image();
  if (canvas.dataset.headDark) headDark.src = canvas.dataset.headDark;
  if (canvas.dataset.headLight) headLight.src = canvas.dataset.headLight;

  const mouthU = 475 / 550;
  const mouthV = 298 / 595;
  const cellWidth = 14;
  const cellHeight = 18;
  const atlasScale = 2;

  const buildAtlas = (glyphs: string[], color: string): HTMLCanvasElement => {
    const offscreen = document.createElement('canvas');
    offscreen.width = glyphs.length * cellWidth * atlasScale;
    offscreen.height = cellHeight * atlasScale;
    const offscreenCtx = offscreen.getContext('2d');
    if (!offscreenCtx) return offscreen;

    offscreenCtx.scale(atlasScale, atlasScale);
    offscreenCtx.font = CANVAS_FONT;
    offscreenCtx.textAlign = 'center';
    offscreenCtx.textBaseline = 'middle';
    offscreenCtx.fillStyle = color;
    glyphs.forEach((glyph, index) => {
      offscreenCtx.fillText(glyph, index * cellWidth + cellWidth * 0.5, cellHeight * 0.52);
    });
    return offscreen;
  };

  const buildAtlases = (): Atlases => ({
    ink: buildAtlas(GLYPH_SET, '#1a1a19'),
    inkMid: buildAtlas(GLYPH_SET, '#5a5a56'),
    chalk: buildAtlas(GLYPH_SET, '#eaeae8'),
    chalkMid: buildAtlas(GLYPH_SET, '#9a9a94'),
    rawInk: buildAtlas(RAW_GLYPHS, '#1a1a19'),
    rawChalk: buildAtlas(RAW_GLYPHS, '#eaeae8'),
  });

  let atlases = buildAtlases();
  void document.fonts.ready.then(() => {
    atlases = buildAtlases();
  });

  const jets = [
    { angle: -0.34, reach: 0.72, startSpread: 4, endSpread: 18, lane: -1, weight: 0.92, speed: 1.4, phase: 0.2 },
    { angle: -0.22, reach: 0.86, startSpread: 5, endSpread: 22, lane: -1, weight: 0.84, speed: 1.8, phase: 1.4 },
    { angle: -0.1, reach: 0.96, startSpread: 6, endSpread: 20, lane: -1, weight: 0.7, speed: 1.25, phase: 2.7 },
    { angle: -0.02, reach: 0.8, startSpread: 4, endSpread: 14, lane: -1, weight: 0.96, speed: 1.6, phase: 3.9 },
    { angle: 0.1, reach: 0.92, startSpread: 5, endSpread: 19, lane: 1, weight: 0.86, speed: 1.5, phase: 0.8 },
    { angle: 0.24, reach: 0.98, startSpread: 6, endSpread: 24, lane: 1, weight: 0.64, speed: 2.0, phase: 2.1 },
    { angle: 0.38, reach: 0.84, startSpread: 5, endSpread: 22, lane: 1, weight: 0.78, speed: 1.35, phase: 4.3 },
    { angle: 0.51, reach: 0.66, startSpread: 4, endSpread: 16, lane: 1, weight: 0.56, speed: 1.7, phase: 5.2 },
  ];

  let seed = 91823;
  const random = (): number => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  const dust = Array.from({ length: 68 }, () => ({
    x: random(),
    y: random(),
    glyph: Math.floor(random() * 6) + 5,
    speed: 0.4 + random() * 0.9,
    phase: random() * Math.PI * 2,
    alpha: 0.14 + random() * 0.28,
  }));

  let cssWidth = 0;
  let cssHeight = 0;
  let devicePixelRatio = 1;

  const resize = (): void => {
    devicePixelRatio = Math.min(window.devicePixelRatio || 1, 2);
    const nextWidth = Math.max(2, canvas.clientWidth);
    const nextHeight = Math.max(2, canvas.clientHeight);
    if (nextWidth === cssWidth && nextHeight === cssHeight) return;

    cssWidth = nextWidth;
    cssHeight = nextHeight;
    canvas.width = Math.round(nextWidth * devicePixelRatio);
    canvas.height = Math.round(nextHeight * devicePixelRatio);
  };

  const drawGlyph = (
    glyphIndex: number,
    centerX: number,
    centerY: number,
    scale: number,
    alpha: number,
    useRaw: boolean,
    isMidTone: boolean,
    darkAmt: number,
  ): void => {
    if (alpha <= 0.02) return;

    const drawWidth = cellWidth * scale;
    const drawHeight = cellHeight * scale;
    const sourceX = glyphIndex * cellWidth * atlasScale;
    const sourceWidth = cellWidth * atlasScale;
    const sourceHeight = cellHeight * atlasScale;

    if (darkAmt < 0.5) {
      const atlas = useRaw
        ? atlases.rawInk
        : isMidTone
          ? atlases.inkMid
          : atlases.ink;
      ctx.globalAlpha = alpha * (1 - darkAmt * 0.35);
      ctx.drawImage(
        atlas,
        sourceX,
        0,
        sourceWidth,
        sourceHeight,
        centerX - drawWidth * 0.5,
        centerY - drawHeight * 0.5,
        drawWidth,
        drawHeight,
      );
    }

    if (darkAmt > 0.05) {
      const atlas = useRaw
        ? atlases.rawChalk
        : isMidTone
          ? atlases.chalkMid
          : atlases.chalk;
      ctx.globalAlpha = alpha * darkAmt;
      ctx.drawImage(
        atlas,
        sourceX,
        0,
        sourceWidth,
        sourceHeight,
        centerX - drawWidth * 0.5,
        centerY - drawHeight * 0.5,
        drawWidth,
        drawHeight,
      );
    }
  };

  return {
    render(timeSec: number, intro: number, tau: number, darkAmt: number): void {
      resize();
      const portrait = cssWidth <= 820 || cssWidth / Math.max(1, cssHeight) < 0.95;

      ctx.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0);

      const backgroundRed = Math.round(lerp(234, 17, darkAmt));
      const backgroundGreen = Math.round(lerp(234, 17, darkAmt));
      const backgroundBlue = Math.round(lerp(232, 16, darkAmt));
      ctx.fillStyle = `rgb(${backgroundRed},${backgroundGreen},${backgroundBlue})`;
      ctx.fillRect(0, 0, cssWidth, cssHeight);

      const headVis = trHeadVis(tau);
      const splitAmt = trSplit(tau);
      const cleanupAmt = trCleanup(tau);
      const speakerAmt = trSpeaker(tau);
      const irisAmt = trIris(tau);

      const headSize = portrait
        ? Math.min(cssWidth * 0.62, cssHeight * 0.35)
        : Math.min(cssWidth * 0.34, cssHeight * 0.58);
      const headAspect = 550 / 595;
      const headWidth = headSize * headAspect;
      const headHeight = headSize;

      const heroHeadX = portrait ? cssWidth * 0.43 : cssWidth * 0.59;
      const heroHeadY = portrait ? cssHeight * 0.29 : cssHeight * 0.52;
      const headDrift = -splitAmt * (portrait ? cssWidth * 0.06 : cssWidth * 0.11);
      const headDrawX = heroHeadX + headDrift - headWidth * 0.5;
      const headDrawY = heroHeadY - headHeight * 0.5;

      const mouthX = headDrawX + headWidth * mouthU;
      const mouthY = headDrawY + headHeight * mouthV;

      const hub2X = portrait ? cssWidth * 0.14 : cssWidth * 0.42;
      const hub2Y = portrait ? cssHeight * 0.33 : cssHeight * 0.5;
      const hub3X = cssWidth * 0.14;
      const hub3Y = portrait ? cssHeight * 0.3 : cssHeight * 0.34;
      const hub4X = cssWidth * 0.16;
      const hub4Y = portrait ? cssHeight * 0.3 : cssHeight * 0.34;

      let originX = lerp(mouthX, hub2X, smoothstep(0.05, 0.75, splitAmt));
      let originY = lerp(mouthY, hub2Y, smoothstep(0.05, 0.75, splitAmt));
      const midFlow = clamp(cleanupAmt + speakerAmt, 0, 1);
      originX = lerp(originX, lerp(hub3X, hub4X, speakerAmt), smoothstep(0.08, 0.72, midFlow));
      originY = lerp(originY, lerp(hub3Y, hub4Y, speakerAmt), smoothstep(0.08, 0.72, midFlow));

      const headAlpha = headVis * intro;
      if (headAlpha > 0.01) {
        const scalePulse = 1.0 + Math.sin(timeSec * 1.6) * 0.008;
        const drawX = headDrawX + headWidth * (1 - scalePulse) * 0.5;
        const drawY = headDrawY + headHeight * (1 - scalePulse) * 0.5;
        const drawWidth = headWidth * scalePulse;
        const drawHeight = headHeight * scalePulse;

        if (darkAmt < 0.98 && headDark.complete && headDark.naturalWidth) {
          ctx.globalAlpha = headAlpha * (1 - darkAmt);
          ctx.drawImage(headDark, drawX, drawY, drawWidth, drawHeight);
        }
        if (darkAmt > 0.02 && headLight.complete && headLight.naturalWidth) {
          ctx.globalAlpha = headAlpha * darkAmt;
          ctx.drawImage(headLight, drawX, drawY, drawWidth, drawHeight);
        }
      }

      for (const particle of dust) {
        const wrappedX = ((particle.x - timeSec * 0.014 * particle.speed) % 1 + 1) % 1;
        const particleX = wrappedX * cssWidth;
        const particleY = particle.y * cssHeight + Math.sin(timeSec * 0.9 + particle.phase) * 14;
        const fade = particle.alpha * intro * (1 - irisAmt * 0.55);
        drawGlyph(particle.glyph, particleX, particleY, 0.72, fade, false, true, darkAmt);
      }

      const jetReach = portrait ? cssWidth * 0.56 : cssWidth * 0.34;
      const splitReach = portrait ? cssWidth * 0.72 : cssWidth * 0.46;
      const midSpan = cssWidth * 0.7;
      const splitGap = portrait ? cssHeight * 0.11 : cssHeight * 0.17;
      const speakerLaneGap = portrait ? 48 : 66;

      const irisCenterX = cssWidth * 0.5;
      const irisCenterY = portrait ? cssHeight * 0.34 : cssHeight * 0.58;
      const irisBaseRadius = Math.min(cssWidth, cssHeight) * (portrait ? 0.22 : 0.33);

      if (cleanupAmt > 0.35 && speakerAmt < 0.5) {
        const gateAlpha = smoothstep(0.35, 0.85, cleanupAmt) * (1 - smoothstep(0.1, 0.5, speakerAmt));
        const gateX = originX + midSpan * 0.48;
        const gateTop = originY - (portrait ? 62 : 84);
        const gateBottom = originY + (portrait ? 62 : 84);

        ctx.save();
        ctx.strokeStyle =
          darkAmt > 0.5
            ? `rgba(234,234,232,${(gateAlpha * 0.34).toFixed(2)})`
            : `rgba(26,26,25,${(gateAlpha * 0.34).toFixed(2)})`;
        ctx.lineWidth = 1;
        ctx.setLineDash([4, 4]);
        ctx.beginPath();
        ctx.moveTo(gateX, gateTop);
        ctx.lineTo(gateX, gateBottom);
        ctx.stroke();
        ctx.setLineDash([]);

        ctx.font = CANVAS_FONT;
        ctx.fillStyle =
          darkAmt > 0.5
            ? `rgba(234,234,232,${(gateAlpha * 0.65).toFixed(2)})`
            : `rgba(26,26,25,${(gateAlpha * 0.65).toFixed(2)})`;
        ctx.textAlign = 'right';
        ctx.fillText('RAW SPEECH', gateX - 14, gateTop - 10);
        ctx.textAlign = 'left';
        ctx.fillText('CLEANED TEXT', gateX + 14, gateTop - 10);
        ctx.restore();
      }

      for (let jetIndex = 0; jetIndex < jets.length; jetIndex++) {
        const jet = jets[jetIndex]!;
        const speakerSlot = jetIndex < 3 ? -1 : jetIndex < 6 ? 0 : 1;
        const maxLength = lerp(jetReach * jet.reach, splitReach, splitAmt);
        const totalLength = lerp(maxLength, midSpan, clamp(cleanupAmt + speakerAmt, 0, 1));
        const columns = Math.max(10, Math.round(totalLength / 10));
        const isMidTone = jet.weight < 0.76;

        for (let column = 0; column < columns; column++) {
          const u = (column / (columns - 1)) * intro;
          if (u <= 0.005) continue;

          const spreadBase = lerp(jet.startSpread, jet.endSpread, Math.pow(u, 0.85));
          const spreadSplit = lerp(spreadBase, 10 + 3 * Math.sin(u * Math.PI), splitAmt);
          const cleanSpread = lerp(18, 7, smoothstep(0.36, 0.6, u));
          const spreadCleanup = lerp(spreadSplit, cleanSpread, cleanupAmt);
          const spreadAll = lerp(spreadCleanup, 7, Math.max(speakerAmt, irisAmt));
          const rowStep = 9.5;
          const rowCount = Math.max(1, Math.round((spreadAll * 2) / rowStep));

          const coneDirX = Math.cos(jet.angle);
          const coneDirY = Math.sin(jet.angle);
          const coneX = originX + coneDirX * (u * maxLength);
          const coneY =
            originY +
            coneDirY * (u * maxLength) +
            Math.sin(u * 6 - timeSec * 2.2 + jet.phase) * 3.5 * u;

          const bend = smoothstep(0.06, 0.62, u);
          const localRipple = Math.sin(u * 8 - timeSec * 1.9 + jet.phase) * 4;
          const cloudRipple = Math.sin(u * 14 - timeSec * 2.9 + jet.phase) * 7;
          const laneRipple = jet.lane < 0 ? localRipple : cloudRipple;
          const splitX = originX + u * splitReach;
          const splitY =
            originY +
            jet.lane * splitGap * bend +
            ((jetIndex % 4) - 1.5) * 8 * (1 - bend * 0.45) +
            laneRipple * bend;

          let centerX = lerp(coneX, splitX, splitAmt);
          let centerY = lerp(coneY, splitY, splitAmt);
          let tangentAngle = lerp(jet.angle, 0, splitAmt);

          let rawNoise = 0;
          if (cleanupAmt > 0.01) {
            const cleanX = originX + u * midSpan;
            const envelope = Math.sin(u * Math.PI);
            const rawMask = 1 - smoothstep(0.36, 0.58, u);
            rawNoise = cleanupAmt * rawMask;
            const spike =
              (Math.sin(u * 42 - timeSec * 4.8 + jet.phase * 4) * 32 +
                Math.cos(u * 61 + jetIndex * 3) * 16) *
              envelope *
              rawMask;
            const cleanRipple = Math.sin(u * 8 - timeSec * 1.4 + jetIndex * 0.4) * 3.5 * (1 - rawMask);
            const cleanY = originY + spike + (jetIndex - 3.5) * 3.2 * rawMask + cleanRipple;
            centerX = lerp(centerX, cleanX, cleanupAmt);
            centerY = lerp(centerY, cleanY, cleanupAmt);
            tangentAngle = lerp(tangentAngle, 0, cleanupAmt);
          }

          let speakerTurnGain = 1;
          if (speakerAmt > 0.01) {
            const speakerX = originX + u * midSpan;
            const burstA =
              smoothstep(0.06, 0.14, u) * (1 - smoothstep(0.34, 0.42, u)) +
              smoothstep(0.68, 0.76, u) * (1 - smoothstep(0.88, 0.96, u));
            const burstB = smoothstep(0.26, 0.34, u) * (1 - smoothstep(0.62, 0.7, u));
            const burstC = smoothstep(0.46, 0.54, u) * (1 - smoothstep(0.84, 0.92, u));
            const laneActive = speakerSlot === -1 ? burstA : speakerSlot === 0 ? burstB : burstC;
            speakerTurnGain = lerp(1, 0.16 + 0.84 * laneActive, speakerAmt);

            const speakerWave =
              Math.sin(u * 22 - timeSec * 1.8 + jet.phase) * (2 + 7 * laneActive);
            const speakerY =
              originY +
              speakerSlot * speakerLaneGap +
              ((jetIndex % 3) - 1) * 3.5 +
              speakerWave;
            centerX = lerp(centerX, speakerX, speakerAmt);
            centerY = lerp(centerY, speakerY, speakerAmt);
            tangentAngle = lerp(tangentAngle, 0, speakerAmt);
          }

          if (irisAmt > 0.01) {
            const angle = u * Math.PI * 2 + jetIndex * 0.14 + timeSec * 0.16;
            const equalizer =
              0.5 +
              0.5 *
                Math.sin(angle * (6 + (jetIndex % 5) * 2) + timeSec * (2 + jet.speed * 0.5) + jet.phase);
            const radius =
              irisBaseRadius + (jetIndex - 3.5) * 4.5 + equalizer * (portrait ? 26 : 44);
            const irisX = irisCenterX + Math.cos(angle) * radius;
            const irisY = irisCenterY + Math.sin(angle) * radius * 0.9;
            centerX = lerp(centerX, irisX, irisAmt);
            centerY = lerp(centerY, irisY, irisAmt);
            tangentAngle = lerp(tangentAngle, angle + Math.PI * 0.5, irisAmt);
          }

          const normalX = -Math.sin(tangentAngle);
          const normalY = Math.cos(tangentAngle);

          const endFade = smoothstep(0, 0.09, u) * (1 - smoothstep(0.76, 1, u));
          const loopFade = lerp(endFade, 0.75, irisAmt);
          const jitterSkip = rawNoise > 0.35 && (column + jetIndex) % 5 === 0 ? 0.45 : 1;

          for (let row = 0; row < rowCount; row++) {
            const rowFraction = rowCount === 1 ? 0 : (row / (rowCount - 1)) * 2 - 1;
            const glyphX = centerX + normalX * rowFraction * spreadAll;
            const glyphY = centerY + normalY * rowFraction * spreadAll;

            const streamPosition = column - Math.floor(timeSec * 14 * jet.speed + jet.phase * 5);
            const radialFalloff = 1 - Math.abs(rowFraction) * 0.55;
            const glyphHeat = clamp(jet.weight * radialFalloff * (1 - u * 0.35), 0.1, 0.95);
            const baseIndex = Math.floor((1 - glyphHeat) * (GLYPH_SET.length - 3));
            const shimmer = Math.abs((streamPosition * 7 + row * 13 + jetIndex * 5) % 4);
            const glyphIndex = clamp(baseIndex + shimmer, 0, GLYPH_SET.length - 1);

            const useRaw = rawNoise > 0.28 && (column + row + jetIndex) % 3 === 0;
            const finalIndex = useRaw
              ? Math.abs((streamPosition + row * 3) % RAW_GLYPHS.length)
              : glyphIndex;

            const cellAlpha = clamp(
              (0.32 + 0.58 * jet.weight) *
                loopFade *
                radialFalloff *
                jitterSkip *
                speakerTurnGain *
                (1 - irisAmt * 0.28),
              0,
              0.92,
            );
            const cellScale = lerp(0.78, 0.92, radialFalloff) * (portrait ? 0.84 : 1);
            drawGlyph(finalIndex, glyphX, glyphY, cellScale, cellAlpha, useRaw, isMidTone, darkAmt);
          }
        }
      }

      if (splitAmt > 0.55 && cleanupAmt < 0.35) {
        const labelAlpha = smoothstep(0.55, 0.92, splitAmt) * (1 - smoothstep(0, 0.35, cleanupAmt));
        if (labelAlpha > 0.02) {
          const tipX = Math.min(cssWidth - 24, originX + splitReach - (portrait ? 20 : 124));
          const inkTone =
            darkAmt > 0.5
              ? `rgba(234,234,232,${(labelAlpha * 0.78).toFixed(2)})`
              : `rgba(26,26,25,${(labelAlpha * 0.78).toFixed(2)})`;
          ctx.font = LABEL_FONT;
          ctx.textAlign = 'right';
          ctx.textBaseline = 'middle';
          ctx.globalAlpha = 1;
          ctx.fillStyle = inkTone;
          ctx.fillText('LOCAL · OFFLINE WHISPER', tipX, originY - splitGap - (portrait ? 22 : 28));
          ctx.fillText('CLOUD · YOUR API KEY', tipX, originY + splitGap + (portrait ? 24 : 30));
        }
      }

      if (speakerAmt > 0.45 && irisAmt < 0.35) {
        const labelAlpha = smoothstep(0.45, 0.88, speakerAmt) * (1 - smoothstep(0, 0.35, irisAmt));
        if (labelAlpha > 0.02) {
          const labelX = Math.max(18, originX - (portrait ? 2 : 12));
          const inkTone =
            darkAmt > 0.5
              ? `rgba(234,234,232,${(labelAlpha * 0.78).toFixed(2)})`
              : `rgba(26,26,25,${(labelAlpha * 0.78).toFixed(2)})`;
          ctx.font = LABEL_FONT;
          ctx.textAlign = portrait ? 'left' : 'right';
          ctx.textBaseline = 'middle';
          ctx.globalAlpha = 1;
          ctx.fillStyle = inkTone;
          ctx.fillText('YOU', labelX, originY - speakerLaneGap - (portrait ? 16 : 0));
          ctx.fillText('SPEAKER 1', labelX, originY - (portrait ? 16 : 0));
          ctx.fillText('SPEAKER 2', labelX, originY + speakerLaneGap - (portrait ? 16 : 0));
        }
      }

      ctx.globalAlpha = 1;
    },
  };
}

function setupScramble(container: HTMLElement) {
  const nodes = Array.from(container.querySelectorAll<HTMLElement>('.scramble-text'));
  const originals = nodes.map((node) => node.textContent ?? '');

  return {
    started: false,
    done: false,
    startTime: 0,
    trigger(now: number, reducedMotion: boolean): void {
      if (this.started) return;
      this.started = true;
      this.startTime = now;
      if (reducedMotion) {
        this.done = true;
        nodes.forEach((node, index) => {
          node.textContent = originals[index] ?? '';
        });
      }
    },
    tick(now: number): void {
      if (!this.started || this.done) return;

      const elapsed = (now - this.startTime) * 0.001;
      let allDone = true;

      nodes.forEach((node, lineIndex) => {
        const text = originals[lineIndex] ?? '';
        const delay = lineIndex * 0.16;
        const localTime = elapsed - delay;
        const resolved = Math.floor(localTime / 0.024);

        if (resolved >= text.length) {
          node.textContent = text;
          return;
        }

        allDone = false;
        if (localTime < 0) {
          node.textContent = '';
          return;
        }

        let html = '';
        for (let index = 0; index < text.length; index++) {
          const character = text[index]!;
          if (character === ' ' || index < resolved) {
            html += character;
          } else if (index < resolved + 5) {
            const glyph =
              GLYPHS[(Math.floor(localTime * 45) + index * 7 + lineIndex * 13) % GLYPHS.length];
            html += `<span class="scramble-char-ghost">${glyph}</span>`;
          }
        }
        node.innerHTML = html;
      });

      if (allDone) this.done = true;
    },
  };
}

function initHomeCinematic(): void {
  const stage = document.getElementById('stage');
  const canvas = document.getElementById('wave-canvas');
  const track = document.getElementById('scroll-track');
  const belowFold = document.querySelector<HTMLElement>('.below-fold');
  const showcaseWrap = document.getElementById('beat-4');
  const showcaseCard = document.getElementById('showcase-card');

  if (
    !(stage instanceof HTMLElement) ||
    !(canvas instanceof HTMLCanvasElement) ||
    !(track instanceof HTMLElement) ||
    !(belowFold instanceof HTMLElement) ||
    !(showcaseWrap instanceof HTMLElement) ||
    !(showcaseCard instanceof HTMLElement)
  ) {
    return;
  }

  const beatElements = [0, 1, 2, 3].map((index) => document.getElementById(`beat-${index}`));
  if (beatElements.some((beat) => !(beat instanceof HTMLElement))) return;
  const beats = beatElements as HTMLElement[];
  const beatHero = beats[0]!;
  const beatRouting = beats[1]!;
  const beatCleanup = beats[2]!;
  const beatSpeakers = beats[3]!;

  const prefersReducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const tabs = Array.from(showcaseWrap.querySelectorAll<HTMLButtonElement>('.app-tab'));
  const panels = Array.from(showcaseWrap.querySelectorAll<HTMLElement>('.app-panel'));
  const scrambles = beats.map((beat) => setupScramble(beat));
  let activeAppTabIndex = 0;

  const selectAppTab = (tab: HTMLButtonElement, moveFocus = false): void => {
    const targetId = tab.getAttribute('aria-controls');
    activeAppTabIndex = Math.max(0, tabs.indexOf(tab));

    tabs.forEach((candidate) => {
      const active = candidate === tab;
      candidate.classList.toggle('is-active', active);
      candidate.setAttribute('aria-selected', String(active));
      candidate.tabIndex = active ? 0 : -1;
    });

    panels.forEach((panel) => {
      const active = panel.id === targetId;
      panel.hidden = !active;
      panel.classList.toggle('is-active', active);
    });

    if (moveFocus) tab.focus();
  };

  const getTrackMetrics = (): { top: number; scrollable: number } => {
    const rect = track.getBoundingClientRect();
    return {
      top: rect.top + window.scrollY,
      scrollable: Math.max(1, track.offsetHeight - window.innerHeight),
    };
  };

  const scrollTo = (top: number): void => {
    window.scrollTo({
      top,
      behavior: prefersReducedMotion ? 'auto' : 'smooth',
    });
  };

  const scrollToAppTab = (index: number): void => {
    const { top, scrollable } = getTrackMetrics();
    const targetS = TAB_SCROLL_S[clamp(index, 0, TAB_SCROLL_S.length - 1)]!;
    scrollTo(top + (targetS / MAX_S) * scrollable);
  };

  tabs.forEach((tab, index) => {
    tab.addEventListener('click', () => {
      selectAppTab(tab);
      scrollToAppTab(index);
    });

    tab.addEventListener('keydown', (event) => {
      let nextIndex = -1;

      if (event.key === 'ArrowRight' || event.key === 'ArrowDown') {
        nextIndex = (index + 1) % tabs.length;
      } else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') {
        nextIndex = (index - 1 + tabs.length) % tabs.length;
      } else if (event.key === 'Home') {
        nextIndex = 0;
      } else if (event.key === 'End') {
        nextIndex = tabs.length - 1;
      }

      if (nextIndex >= 0) {
        event.preventDefault();
        const nextTab = tabs[nextIndex];
        if (nextTab) {
          selectAppTab(nextTab, true);
          scrollToAppTab(nextIndex);
        }
      }
    });
  });

  const renderer = initAsciiEngine(canvas);
  if (!renderer) stage.classList.add('no-webgl');

  const windowOpacity = (s: number, inStart: number, inEnd: number, outStart: number, outEnd: number): number => {
    return smoothstep(inStart, inEnd, s) * (1 - smoothstep(outStart, outEnd, s));
  };

  const setBeatState = (beat: HTMLElement, opacity: number, transform: string): void => {
    beat.style.opacity = opacity.toFixed(3);
    beat.style.transform = transform;
    const visible = opacity > 0.08;
    beat.classList.toggle('is-visible', visible);
    beat.inert = !visible;
  };

  const updateUI = (s: number, now: number): void => {
    // Let the downloads section scroll over the fixed stage before hiding it.
    // Hiding at the track boundary exposes an empty viewport while downloads
    // are still entering from below.
    const belowFoldTop = belowFold.getBoundingClientRect().top;
    stage.classList.toggle('is-past', belowFoldTop <= 0);

    const heroOpacity = 1 - smoothstep(1.9, 3.35, s);
    const heroY = -smoothstep(1.6, 3.6, s) * 56;
    setBeatState(beatHero, heroOpacity, `translate3d(0, ${heroY.toFixed(1)}px, 0)`);
    if (heroOpacity > 0.2) scrambles[0]?.trigger(now, prefersReducedMotion);

    const routingOpacity = windowOpacity(s, 3.3, 4.35, 6.45, 7.65);
    const routingY = (1 - smoothstep(3.3, 4.5, s)) * 34 - smoothstep(6.45, 7.75, s) * 44;
    setBeatState(beatRouting, routingOpacity, `translate3d(0, ${routingY.toFixed(1)}px, 0)`);
    if (routingOpacity > 0.15) scrambles[1]?.trigger(now, prefersReducedMotion);

    const centerX = window.innerWidth <= 820 ? '0%' : '-50%';

    const cleanupOpacity = windowOpacity(s, 7.7, 8.75, 11.05, 12.15);
    const cleanupY = (1 - smoothstep(7.7, 8.9, s)) * 32 - smoothstep(11.05, 12.25, s) * 42;
    setBeatState(beatCleanup, cleanupOpacity, `translate3d(${centerX}, ${cleanupY.toFixed(1)}px, 0)`);
    if (cleanupOpacity > 0.15) scrambles[2]?.trigger(now, prefersReducedMotion);

    const speakersOpacity = windowOpacity(s, 12.1, 13.15, 15.65, 16.95);
    const speakersY = (1 - smoothstep(12.1, 13.3, s)) * 32 - smoothstep(15.65, 17.05, s) * 42;
    setBeatState(beatSpeakers, speakersOpacity, `translate3d(${centerX}, ${speakersY.toFixed(1)}px, 0)`);
    if (speakersOpacity > 0.15) scrambles[3]?.trigger(now, prefersReducedMotion);

    scrambles.forEach((scramble) => scramble.tick(now));

    const reveal = smoothstep(17, 20, s);
    const wrapOpacity = smoothstep(16.8, 18.1, s);
    const tilt = lerp(46, 0, reveal);
    const rise = lerp(window.innerHeight * 0.28, 0, reveal);
    const scale = lerp(0.92, 1, reveal);

    showcaseWrap.style.opacity = wrapOpacity.toFixed(3);
    const showcaseVisible = wrapOpacity > 0.2;
    showcaseWrap.classList.toggle('is-visible', showcaseVisible);
    showcaseWrap.inert = !showcaseVisible;
    showcaseCard.style.transform = `translate3d(0, ${rise.toFixed(1)}px, 0) rotateX(${tilt.toFixed(2)}deg) scale(${scale.toFixed(4)})`;

    if (s >= 16.8 && tabs.length > 0) {
      const scrollTabIndex = clamp(
        s < 22 ? 0 : s < 24.4 ? 1 : s < 26.8 ? 2 : 3,
        0,
        tabs.length - 1,
      );
      if (scrollTabIndex !== activeAppTabIndex) {
        const nextTab = tabs[scrollTabIndex];
        if (nextTab) selectAppTab(nextTab, false);
      }
    }
  };

  let smoothedS = 0;
  let lastNow = performance.now();
  const startNow = lastNow;
  let darkMix = document.documentElement.classList.contains('dark') ? 1 : 0;

  const frame = (now: number): void => {
    const delta = Math.min(64, Math.max(1, now - lastNow));
    lastNow = now;

    const { top, scrollable } = getTrackMetrics();
    const rawS = clamp(((window.scrollY - top) / scrollable) * MAX_S, 0, MAX_S);

    if (prefersReducedMotion) {
      smoothedS = rawS;
    } else {
      smoothedS += (rawS - smoothedS) * (1 - Math.exp(-delta / 140));
    }

    const elapsed = (now - startNow) * 0.001;
    const intro = prefersReducedMotion ? 1 : smoothstep(0.05, 1.4, elapsed);
    const waveTime = prefersReducedMotion ? 1.4 : elapsed;
    const tau = mapStoryTime(smoothedS);
    const darkTarget = document.documentElement.classList.contains('dark') ? 1 : 0;

    if (prefersReducedMotion) {
      darkMix = darkTarget;
    } else {
      darkMix += (darkTarget - darkMix) * (1 - Math.exp(-delta / 65));
    }

    updateUI(smoothedS, now);
    if (renderer && !stage.classList.contains('is-past')) {
      renderer.render(waveTime, intro, tau, darkMix);
    }

    requestAnimationFrame(frame);
  };

  requestAnimationFrame(frame);
}

initHomeCinematic();
