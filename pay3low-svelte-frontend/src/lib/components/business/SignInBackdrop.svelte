<script lang="ts">
  import { onMount } from "svelte";

  let canvas: HTMLCanvasElement;

  // Illustrative curves for the signed-out screen, independent of merchant data.
  const frontSeries = [.18, .24, .20, .36, .31, .46, .42, .57, .51, .67, .60, .77, .70, .88, .81];
  const backSeries = [.11, .13, .22, .18, .27, .23, .35, .29, .41, .38, .52, .48, .55, .50, .64];

  function curve(values: number[], left: number, right: number, top: number, bottom: number) {
    const points = values.map((value, index) => ({
      x: left + (right - left) * index / (values.length - 1),
      y: bottom - (bottom - top) * value,
    }));
    const path = new Path2D();
    path.moveTo(points[0].x, points[0].y);
    for (let index = 1; index < points.length; index += 1) {
      const previous = points[index - 1];
      const point = points[index];
      const mid = (previous.x + point.x) / 2;
      path.bezierCurveTo(mid, previous.y, mid, point.y, point.x, point.y);
    }
    return { path, points };
  }

  onMount(() => {
    const context = canvas.getContext("2d");
    if (!context) return;

    const draw = () => {
      const { width, height } = canvas.getBoundingClientRect();
      if (!width || !height) return;
      const scale = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.round(width * scale);
      canvas.height = Math.round(height * scale);
      context.scale(scale, scale);

      const theme = getComputedStyle(canvas);
      const accent = theme.getPropertyValue("--color-accent-strong").trim();
      const left = width * .04;
      const right = width - left;
      const compact = width <= 680;
      const top = height * (compact ? .02 : .08);
      const bottom = height * (compact ? .96 : .88);

      const grid = new Path2D();
      for (let x = width / 2 % 48; x < width; x += 48) {
        grid.moveTo(x, 0);
        grid.lineTo(x, height);
      }
      for (let y = height / 2 % 48; y < height; y += 48) {
        grid.moveTo(0, y);
        grid.lineTo(width, y);
      }
      context.globalAlpha = .65;
      context.strokeStyle = theme.getPropertyValue("--color-border").trim();
      context.stroke(grid);

      const front = curve(frontSeries, left, right, top, bottom);
      const area = new Path2D(front.path);
      area.lineTo(right, bottom);
      area.lineTo(left, bottom);
      area.closePath();
      const fill = context.createLinearGradient(0, top, 0, bottom);
      fill.addColorStop(0, theme.getPropertyValue("--color-accent-soft").trim());
      fill.addColorStop(1, "transparent");
      context.globalAlpha = 1;
      context.fillStyle = fill;
      context.fill(area);

      context.globalAlpha = .35;
      context.lineWidth = 1.5;
      context.strokeStyle = theme.getPropertyValue("--color-violet").trim();
      context.stroke(curve(backSeries, left, right, top, bottom).path);

      context.globalAlpha = .8;
      context.lineWidth = 2;
      context.strokeStyle = accent;
      context.stroke(front.path);
      context.fillStyle = accent;
      for (const index of [3, 10, 13]) {
        const { x, y } = front.points[index];
        context.beginPath();
        context.arc(x, y, 3, 0, Math.PI * 2);
        context.fill();
      }
    };

    const resize = new ResizeObserver(draw);
    const theme = new MutationObserver(draw);
    resize.observe(canvas);
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => {
      resize.disconnect();
      theme.disconnect();
    };
  });
</script>

<canvas bind:this={canvas} aria-hidden="true"></canvas>

<style>
  canvas {
    position: absolute;
    inset: 0;
    z-index: -1;
    width: 100%;
    height: 100%;
    pointer-events: none;
    mask-image: radial-gradient(ellipse at center, black 44%, transparent 76%);
  }
  @media (max-width: 680px) {
    canvas { mask-image: linear-gradient(transparent, black 16%, black 84%, transparent); }
  }
</style>
