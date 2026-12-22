import type { LayoutRoute, NodePlacement } from "./layout";

// ---------------------------------------------------------------------------
// Edge geometry (orthogonal lanes between columns / ECS rows so lines avoid cards)
// ---------------------------------------------------------------------------

export interface EdgeGeometry {
  d: string;
  sx: number;
  sy: number;
  tx: number;
  ty: number;
  mx: number;
  my: number;
}

function roundedPolyline(
  rawPoints: { x: number; y: number }[],
  radius = 10,
): string {
  const points = rawPoints.filter(
    (point, index) =>
      index === 0 ||
      Math.hypot(
        point.x - rawPoints[index - 1].x,
        point.y - rawPoints[index - 1].y,
      ) > 0.01,
  );
  if (points.length === 0) return "";
  if (points.length === 1) return `M ${points[0].x} ${points[0].y}`;
  let d = `M ${points[0].x} ${points[0].y}`;
  for (let index = 1; index < points.length - 1; index += 1) {
    const prev = points[index - 1];
    const cur = points[index];
    const next = points[index + 1];
    const len1 = Math.hypot(cur.x - prev.x, cur.y - prev.y);
    const len2 = Math.hypot(next.x - cur.x, next.y - cur.y);
    const r = Math.min(radius, len1 / 2, len2 / 2);
    if (r < 0.5) {
      d += ` L ${cur.x} ${cur.y}`;
      continue;
    }
    const beforeX = cur.x - ((cur.x - prev.x) / len1) * r;
    const beforeY = cur.y - ((cur.y - prev.y) / len1) * r;
    const afterX = cur.x + ((next.x - cur.x) / len2) * r;
    const afterY = cur.y + ((next.y - cur.y) / len2) * r;
    d += ` L ${beforeX} ${beforeY} Q ${cur.x} ${cur.y} ${afterX} ${afterY}`;
  }
  const last = points[points.length - 1];
  d += ` L ${last.x} ${last.y}`;
  return d;
}

function labelAnchorForPoints(points: { x: number; y: number }[]): {
  x: number;
  y: number;
} {
  let bestLength = -1;
  let anchor = {
    x: (points[0].x + points[points.length - 1].x) / 2,
    y: (points[0].y + points[points.length - 1].y) / 2,
  };
  for (let index = 1; index < points.length; index += 1) {
    const a = points[index - 1];
    const b = points[index];
    if (Math.abs(a.y - b.y) < 0.5) {
      const length = Math.abs(b.x - a.x);
      if (length > bestLength) {
        bestLength = length;
        anchor = { x: (a.x + b.x) / 2, y: a.y };
      }
    }
  }
  return anchor;
}

export function routeEdge(
  source: NodePlacement,
  target: NodePlacement,
  route: LayoutRoute,
  index: number,
): EdgeGeometry {
  const laneShift = [-4, 0, 4][index % 3];
  const gutterShift = [-5, 0, 5][index % 3];
  const centerX = (placement: NodePlacement) => placement.x + placement.w / 2;
  const rowOf = (placement: NodePlacement) =>
    Math.round(
      (placement.y - route.gridStartY) / (route.serverH + route.rowGap),
    );
  const laneAboveServer = (row: number) =>
    route.gridStartY +
    row * (route.serverH + route.rowGap) -
    route.rowGap / 2 +
    laneShift;
  const laneBelowServer = (row: number) =>
    route.gridStartY +
    (row + 1) * (route.serverH + route.rowGap) -
    route.rowGap / 2 +
    laneShift;
  const toolRowOf = (placement: NodePlacement) =>
    Math.round(
      (placement.y - route.toolsGridTop) / (route.toolH + route.toolRowGap),
    );
  const laneAboveTool = (row: number) =>
    route.toolsGridTop +
    row * (route.toolH + route.toolRowGap) -
    route.toolRowGap / 2 +
    laneShift;
  const nearestGutter = (x: number) => {
    if (route.gutters.length === 0) return route.gridStartX + route.serverW / 2;
    let best = route.gutters[0];
    for (const gutter of route.gutters) {
      if (Math.abs(gutter - x) < Math.abs(best - x)) best = gutter;
    }
    return best + gutterShift;
  };
  let points: { x: number; y: number }[] = [];

  if (source.variant === "elb" && target.variant === "server") {
    const sx = centerX(source);
    const sy = source.y + source.h;
    const tcx = centerX(target);
    const corridorY = route.corridorIngressY + laneShift;
    const gutterX = nearestGutter(tcx);
    const targetLane = laneAboveServer(rowOf(target));
    points = [
      { x: sx, y: sy },
      { x: sx, y: corridorY },
      { x: gutterX, y: corridorY },
      { x: gutterX, y: targetLane },
      { x: tcx, y: targetLane },
      { x: tcx, y: target.y },
    ];
  } else if (source.variant === "server" && target.variant === "tool") {
    const scx = centerX(source);
    const sy = source.y + source.h;
    const sourceLane = laneBelowServer(rowOf(source));
    const tcx = centerX(target);
    const toolLane = laneAboveTool(toolRowOf(target));
    const gutterX = nearestGutter(tcx);
    points = [
      { x: scx, y: sy },
      { x: scx, y: sourceLane },
      { x: gutterX, y: sourceLane },
      { x: gutterX, y: toolLane },
      { x: tcx, y: toolLane },
      { x: tcx, y: target.y },
    ];
  } else if (source.variant === "tool" && target.variant === "server") {
    const scx = centerX(source);
    const sy = source.y;
    const toolLane = laneAboveTool(toolRowOf(source));
    const tcx = centerX(target);
    const targetLane = laneAboveServer(rowOf(target));
    const gutterX = nearestGutter(tcx);
    points = [
      { x: scx, y: sy },
      { x: scx, y: toolLane },
      { x: gutterX, y: toolLane },
      { x: gutterX, y: targetLane },
      { x: tcx, y: targetLane },
      { x: tcx, y: target.y },
    ];
  } else if (source.variant === "server" && target.variant === "server") {
    const scx = centerX(source);
    const sy = source.y + source.h;
    const sourceLane = laneBelowServer(rowOf(source));
    const tcx = centerX(target);
    const targetLane = laneAboveServer(rowOf(target));
    const gutterX = nearestGutter((scx + tcx) / 2);
    points = [
      { x: scx, y: sy },
      { x: scx, y: sourceLane },
      { x: gutterX, y: sourceLane },
      { x: gutterX, y: targetLane },
      { x: tcx, y: targetLane },
      { x: tcx, y: target.y },
    ];
  } else {
    const sx = centerX(source);
    const sy = source.y + source.h;
    const tx = centerX(target);
    const ty = target.y;
    const midY = (sy + ty) / 2 + laneShift;
    points = [
      { x: sx, y: sy },
      { x: sx, y: midY },
      { x: tx, y: midY },
      { x: tx, y: ty },
    ];
  }

  const first = points[0];
  const last = points[points.length - 1];
  const anchor = labelAnchorForPoints(points);
  return {
    d: roundedPolyline(points),
    sx: first.x,
    sy: first.y,
    tx: last.x,
    ty: last.y,
    mx: anchor.x,
    my: anchor.y,
  };
}
