import type { RegistryConfig, TopologyEdge, TopologyNode } from "./types";

// ---------------------------------------------------------------------------
// Layout helpers
// ---------------------------------------------------------------------------

export type Variant =
  | "server"
  | "elb"
  | "tool"
  | "registry"
  | "host"
  | "storage"
  | "eip"
  | "compact";

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface NodePlacement extends Rect {
  variant: Variant;
}

export interface PanelBox extends Rect {
  tone: "region" | "ingress" | "vpc" | "subnet" | "registry" | "hosts" | "storage";
  label: string;
  sublabel?: string;
  nodeId?: string;
  tags?: string[];
}

export interface VpcInfo {
  vpc: TopologyNode;
  subnets: TopologyNode[];
  nodes: TopologyNode[];
}

export interface EmptyVpcBox extends Rect {
  vpc: TopologyNode;
  subnets: TopologyNode[];
  nodes: TopologyNode[];
}

export interface SecondaryRegionBox extends Rect {
  region: string;
  vpcs: VpcInfo[];
  looseNodes: TopologyNode[];
}

export interface FooterBox {
  x: number;
  y: number;
  w: number;
  h: number;
  sgIds: string[];
}

export interface EmbeddedMaps {
  eipByTarget: Map<string, TopologyNode[]>;
  bandwidthByEip: Map<string, TopologyNode>;
  evsByServer: Map<string, TopologyNode[]>;
  hssByServer: Map<string, TopologyNode[]>;
  kmsByEvs: Map<string, TopologyNode>;
  listenersByElb: Map<string, TopologyNode[]>;
  certsByListener: Map<string, TopologyNode[]>;
  sgByTool: Map<string, TopologyNode[]>;
  dcsNodesByDcs: Map<string, TopologyNode[]>;
  servicesByServer: Map<string, TopologyNode[]>;
  hostByServer: Map<string, TopologyNode>;
  embeddedIds: Set<string>;
}

function pushToMap(
  map: Map<string, TopologyNode[]>,
  key: string,
  node: TopologyNode,
) {
  const list = map.get(key) ?? [];
  if (!list.some((item) => item.id === node.id)) list.push(node);
  map.set(key, list);
}

function buildEmbedded(
  visibleNodes: TopologyNode[],
  visibleEdges: TopologyEdge[],
): EmbeddedMaps {
  const nodeMap = new Map(visibleNodes.map((n) => [n.id, n]));
  const maps: EmbeddedMaps = {
    eipByTarget: new Map(),
    bandwidthByEip: new Map(),
    evsByServer: new Map(),
    hssByServer: new Map(),
    kmsByEvs: new Map(),
    listenersByElb: new Map(),
    certsByListener: new Map(),
    sgByTool: new Map(),
    dcsNodesByDcs: new Map(),
    servicesByServer: new Map(),
    hostByServer: new Map(),
    embeddedIds: new Set(),
  };
  for (const edge of visibleEdges) {
    const source = nodeMap.get(edge.source);
    const target = nodeMap.get(edge.target);
    if (!source || !target) continue;
    if (edge.kind === "bound_to" && source.kind === "cloud_eip") {
      if (target.kind === "cloud_instance" || target.kind === "cloud_elb") {
        pushToMap(maps.eipByTarget, target.id, source);
        maps.embeddedIds.add(source.id);
      }
    } else if (edge.kind === "uses_bandwidth" && source.kind === "cloud_eip") {
      if (target.kind === "cloud_bandwidth") {
        maps.bandwidthByEip.set(source.id, target);
        maps.embeddedIds.add(target.id);
      }
    } else if (edge.kind === "attached_to" && source.kind === "cloud_evs") {
      if (target.kind === "cloud_instance") {
        pushToMap(maps.evsByServer, target.id, source);
        maps.embeddedIds.add(source.id);
      }
    } else if (edge.kind === "protects" && source.kind === "cloud_hss_host") {
      if (target.kind === "cloud_instance") {
        pushToMap(maps.hssByServer, target.id, source);
        maps.embeddedIds.add(source.id);
      }
    } else if (edge.kind === "encrypted_by" && source.kind === "cloud_evs") {
      if (target.kind === "cloud_kms_key") {
        maps.kmsByEvs.set(source.id, target);
      }
    } else if (edge.kind === "has_listener" && source.kind === "cloud_elb") {
      if (target.kind === "cloud_listener") {
        pushToMap(maps.listenersByElb, source.id, target);
        maps.embeddedIds.add(target.id);
      }
    } else if (edge.kind === "uses_cert" && source.kind === "cloud_listener") {
      if (target.kind === "cloud_certificate") {
        pushToMap(maps.certsByListener, source.id, target);
      }
    } else if (edge.kind === "uses_security_group") {
      if (
        ["cloud_rds", "cloud_dcs", "cloud_rocketmq"].includes(source.kind) &&
        target.kind === "cloud_security_group"
      ) {
        pushToMap(maps.sgByTool, source.id, target);
        maps.embeddedIds.add(target.id);
      }
    } else if (edge.kind === "node_of" && source.kind === "cloud_dcs_node") {
      if (target.kind === "cloud_dcs") {
        pushToMap(maps.dcsNodesByDcs, target.id, source);
        maps.embeddedIds.add(source.id);
      }
    } else if (edge.kind === "runs_on" && source.kind === "service_instance") {
      if (target.kind === "cloud_instance" || target.kind === "host") {
        pushToMap(maps.servicesByServer, target.id, source);
        maps.embeddedIds.add(source.id);
      }
    } else if (
      edge.kind === "hosted_on" &&
      source.kind === "cloud_instance" &&
      target.kind === "host"
    ) {
      maps.hostByServer.set(source.id, target);
    }
  }
  return maps;
}

function regionResourceId(node: TopologyNode): string {
  return node.id.split(":").pop() ?? node.id;
}

function metricsSortedName(nodes: TopologyNode[]): TopologyNode[] {
  return [...nodes].sort((a, b) => {
    if (a.kind === "cloud_instance" && b.kind === "cloud_instance") {
      const prodFirst = (label: string) => (label.includes("prod") ? 0 : 1);
      const diff = prodFirst(a.label) - prodFirst(b.label);
      if (diff !== 0) return diff;
    }
    return a.label.localeCompare(b.label, undefined, { numeric: true });
  });
}

export interface LayoutRoute {
  corridorIngressY: number;
  gridStartX: number;
  gridStartY: number;
  gridCols: number;
  gridRows: number;
  serverW: number;
  serverH: number;
  colGap: number;
  rowGap: number;
  gutters: number[];
  toolsGridTop: number;
  toolCols: number;
  toolW: number;
  toolH: number;
  toolRowGap: number;
}

export interface LayoutResult {
  width: number;
  height: number;
  placements: Map<string, NodePlacement>;
  panels: PanelBox[];
  secondary: SecondaryRegionBox[];
  emptyVpcs: EmptyVpcBox[];
  footer: FooterBox | null;
  embedded: EmbeddedMaps;
  servicesByRegistry: Map<string, TopologyNode[]>;
  mainRegion: string;
  headings: { x: number; y: number; label: string }[];
  route: LayoutRoute;
}

export function computeLayout(
  visibleNodes: TopologyNode[],
  visibleEdges: TopologyEdge[],
  configs: RegistryConfig[],
): LayoutResult {
  const embedded = buildEmbedded(visibleNodes, visibleEdges);
  const nodeMap = new Map(visibleNodes.map((n) => [n.id, n]));
  const placements = new Map<string, NodePlacement>();
  const panels: PanelBox[] = [];
  const emptyVpcs: EmptyVpcBox[] = [];
  const secondary: SecondaryRegionBox[] = [];
  const headings: { x: number; y: number; label: string }[] = [];
  const servicesByRegistry = new Map<string, TopologyNode[]>();

  // KMS keys, SSH keypairs and ops-host cards are intentionally not drawn on
  // the architecture canvas (hosts surface as SSH badges on ECS cards).
  const HIDDEN_KINDS = new Set(["host", "cloud_kms_key", "cloud_keypair"]);

  const regionNodes = new Map<string, TopologyNode[]>();
  for (const node of visibleNodes) {
    if (HIDDEN_KINDS.has(node.kind)) continue;
    const region = node.meta.region;
    if (node.kind.startsWith("cloud_") && region) {
      const list = regionNodes.get(region) ?? [];
      list.push(node);
      regionNodes.set(region, list);
    }
  }
  const scoreRegion = (nodes: TopologyNode[]) =>
    nodes.reduce((sum, node) => {
      if (node.kind === "cloud_instance") return sum + 100;
      if (node.kind === "cloud_elb") return sum + 30;
      if (["cloud_rds", "cloud_dcs", "cloud_rocketmq"].includes(node.kind))
        return sum + 20;
      if (node.kind === "cloud_smn_topic") return sum + 5;
      return sum + 1;
    }, 0);
  // Regions are stacked top-to-bottom, busiest region first.
  const regionEntries = Array.from(regionNodes.entries()).sort(
    (a, b) =>
      b[1].length - a[1].length ||
      scoreRegion(b[1]) - scoreRegion(a[1]) ||
      a[0].localeCompare(b[0]),
  );
  const mainRegion = regionEntries[0]?.[0] ?? "";
  const mainNodes = mainRegion ? regionNodes.get(mainRegion) ?? [] : [];
  const secondaryRegions = regionEntries.slice(1);

  const byKind = (kind: string) => mainNodes.filter((node) => node.kind === kind);
  const allKind = (kind: string) => visibleNodes.filter((node) => node.kind === kind);

  // ECS → VPC assignment via HSS protect edge (HSS meta carries vpc_id).
  const ecsVpc = new Map<string, string>();
  for (const edge of visibleEdges) {
    if (edge.kind !== "protects") continue;
    const hss = nodeMap.get(edge.source);
    if (hss?.kind === "cloud_hss_host" && hss.meta.vpc_id && !ecsVpc.has(edge.target)) {
      ecsVpc.set(edge.target, hss.meta.vpc_id);
    }
  }

  const sgNodesAll = byKind("cloud_security_group");
  const subnetsAll = byKind("cloud_subnet");
  const vpcs = byKind("cloud_vpc").sort((a, b) => a.label.localeCompare(b.label));
  const vpcScore = (vpc: TopologyNode) => {
    const rid = regionResourceId(vpc);
    let score = 0;
    for (const node of mainNodes) {
      if (node.meta.vpc_id === rid) score += 1;
      if (node.kind === "cloud_instance" && ecsVpc.get(node.id) === rid) score += 1;
      if (node.kind === "cloud_subnet" && node.meta.vpc_id === rid) score += 2;
    }
    for (const edge of visibleEdges) {
      if ((edge.kind === "in_vpc" || edge.kind === "in_subnet") && edge.target === vpc.id)
        score += 3;
    }
    return score;
  };
  const sortedVpcs = [...vpcs].sort((a, b) => vpcScore(b) - vpcScore(a));
  const primaryVpc = sortedVpcs[0] ?? null;
  const primaryRid = primaryVpc ? regionResourceId(primaryVpc) : null;
  const subnetsForVpc = (vpc: TopologyNode) => {
    const rid = regionResourceId(vpc);
    return subnetsAll.filter(
      (subnet) =>
        subnet.meta.vpc_id === rid ||
        visibleEdges.some(
          (edge) =>
            edge.kind === "in_vpc" && edge.source === subnet.id && edge.target === vpc.id,
        ),
    );
  };
  const primarySubnets = primaryVpc ? subnetsForVpc(primaryVpc) : [];
  const primarySubnet = primarySubnets[0] ?? null;

  const nodeVpcRid = (node: TopologyNode): string => {
    if (node.kind === "cloud_vpc") return regionResourceId(node);
    if (node.meta.vpc_id) return node.meta.vpc_id;
    if (node.kind === "cloud_instance") return ecsVpc.get(node.id) ?? primaryRid ?? "";
    return primaryRid ?? "";
  };

  const serversAll = metricsSortedName(byKind("cloud_instance"));
  const toolsAll = [
    ...byKind("cloud_rds"),
    ...byKind("cloud_dcs"),
    ...byKind("cloud_rocketmq"),
    ...byKind("cloud_smn_topic"),
  ].sort((a, b) => a.kind.localeCompare(b.kind) || a.label.localeCompare(b.label));
  const servers = serversAll.filter(
    (node) => !primaryRid || (nodeVpcRid(node) || primaryRid) === primaryRid,
  );
  const tools = toolsAll.filter(
    (node) => !primaryRid || (nodeVpcRid(node) || primaryRid) === primaryRid,
  );

  const elbs = byKind("cloud_elb").sort((a, b) => a.label.localeCompare(b.label));
  const eips = byKind("cloud_eip").sort((a, b) => a.label.localeCompare(b.label));
  const certs = byKind("cloud_certificate").sort((a, b) =>
    a.label.localeCompare(b.label),
  );
  const unboundListeners = byKind("cloud_listener").filter(
    (n) => !embedded.embeddedIds.has(n.id),
  );
  const unboundEvs = byKind("cloud_evs").filter(
    (n) => !embedded.embeddedIds.has(n.id),
  );
  const unboundHss = byKind("cloud_hss_host").filter(
    (n) => !embedded.embeddedIds.has(n.id),
  );
  const unboundSg = sgNodesAll.filter((n) => !embedded.embeddedIds.has(n.id));

  const otherVpcInfos: VpcInfo[] = sortedVpcs.slice(1).map((vpc) => {
    const rid = regionResourceId(vpc);
    const subnets = subnetsForVpc(vpc);
    const nodes = mainNodes.filter(
      (node) =>
        !HIDDEN_KINDS.has(node.kind) &&
        !["cloud_vpc", "cloud_subnet", "cloud_eip", "cloud_elb", "cloud_listener", "cloud_certificate", "cloud_security_group", "cloud_evs", "cloud_hss_host", "cloud_obs_bucket"].includes(
          node.kind,
        ) && nodeVpcRid(node) === rid,
    );
    return { vpc, subnets, nodes };
  });
  const hasOtherVpcs = otherVpcInfos.length > 0;

  const registries = allKind("registry").sort((a, b) =>
    a.label.localeCompare(b.label),
  );
  for (const service of allKind("service")) {
    const registryId = service.meta.registry_id;
    if (registryId) pushToMap(servicesByRegistry, `registry:${registryId}`, service);
  }

  // --- Vertical flow geometry ---
  // Top→bottom: 公网入口 → VPC / 子网 / ECS / 公共服务·中间件 → 注册配置中心 → 其他 VPC → 存储与安全
  const PAD = 24;
  const SECTION_GAP = 24;
  const SERVER_W = 280;
  const SERVER_H = 190;
  const GRID_COLS = 5;
  const GRID_COL_GAP = 24;
  const GRID_ROW_GAP = 34;
  const VPC_PAD = 16;
  const SUB_PAD = 14;
  const TOOL_W = 280;
  const TOOL_H = 166;
  const TOOL_COLS = 5;
  const TOOL_TITLE_H = 36;
  const STORAGE_H = 58;
  const STORAGE_GAP = 8;
  const ELB_W = 316;
  const ELB_GAP = 16;

  const gridW = GRID_COLS * SERVER_W + (GRID_COLS - 1) * GRID_COL_GAP;
  const subnetW = gridW + SUB_PAD * 2;
  const vpcW = subnetW + VPC_PAD * 2;
  const contentW = vpcW;
  const REGION_PAD = mainRegion ? 14 : 0;
  const regionW = contentW + REGION_PAD * 2;
  const regionX = PAD;
  const contentX = regionX + REGION_PAD;
  const vpcX = contentX;
  const gridStartX = vpcX + VPC_PAD + SUB_PAD;
  const bandTop = mainRegion ? PAD + 40 : PAD;

  const gutterXs: number[] = [];
  for (let index = 1; index < GRID_COLS; index += 1) {
    gutterXs.push(
      gridStartX + index * (SERVER_W + GRID_COL_GAP) - GRID_COL_GAP / 2,
    );
  }

  // Order ECS cards by the ELB forwarding group so ingress sits above its targets.
  const elbRank = new Map(elbs.map((elb, index) => [elb.id, index]));
  const serverElbRank = new Map<string, number>();
  for (const edge of visibleEdges) {
    if (edge.kind !== "forwards_to") continue;
    const rank = elbRank.get(edge.source);
    if (rank === undefined) continue;
    if (nodeMap.get(edge.target)?.kind !== "cloud_instance") continue;
    const prev = serverElbRank.get(edge.target);
    if (prev === undefined || rank < prev) serverElbRank.set(edge.target, rank);
  }
  const serverBase = metricsSortedName(servers);
  const serverBaseIndex = new Map(serverBase.map((node, index) => [node.id, index]));
  const orderedServers = [...serverBase].sort((a, b) => {
    const ra = serverElbRank.get(a.id) ?? 999;
    const rb = serverElbRank.get(b.id) ?? 999;
    if (ra !== rb) return ra - rb;
    return (serverBaseIndex.get(a.id) ?? 0) - (serverBaseIndex.get(b.id) ?? 0);
  });
  const serverIndex = new Map(orderedServers.map((node, index) => [node.id, index]));
  const ecsCenterX = (index: number) =>
    gridStartX + (index % GRID_COLS) * (SERVER_W + GRID_COL_GAP) + SERVER_W / 2;

  // --- Public ingress row (top) ---
  const unboundEips = eips.filter((n) => !embedded.embeddedIds.has(n.id));
  const ingressTagNodes = [...certs, ...unboundListeners, ...unboundEips];
  let ingressTagRows = 0;
  if (ingressTagNodes.length > 0) {
    let used = 0;
    ingressTagRows = 1;
    for (const tag of ingressTagNodes) {
      const estimate =
        tag.kind === "cloud_certificate"
          ? tag.label.length * 6 + 30
          : tag.kind === "cloud_eip"
            ? (tag.meta.public_ip ?? tag.label).length * 6 + 46
            : 72;
      if (used > 0 && used + estimate + 4 > contentW - 24) {
        ingressTagRows += 1;
        used = estimate;
      } else {
        used += estimate + 4;
      }
    }
  }
  const ingressBodyTop =
    bandTop + (ingressTagRows > 0 ? 40 + ingressTagRows * 24 + 6 : 44);
  const elbInfo = elbs.map((elb) => {
    const listeners = embedded.listenersByElb.get(elb.id) ?? [];
    const boundEips = embedded.eipByTarget.get(elb.id) ?? [];
    const listenerRows = Math.max(1, Math.ceil(listeners.length / 3));
    const eipRows = Math.max(1, boundEips.length);
    const h =
      78 +
      listenerRows * 24 +
      eipRows * 24 +
      (listeners.length === 0 ? 8 : 0) +
      (boundEips.length === 0 ? 8 : 0);
    const xs: number[] = [];
    for (const edge of visibleEdges) {
      if (edge.kind !== "forwards_to" || edge.source !== elb.id) continue;
      const index = serverIndex.get(edge.target);
      if (index !== undefined) xs.push(ecsCenterX(index));
    }
    const desiredX =
      (xs.length > 0
        ? xs.reduce((a, b) => a + b, 0) / xs.length
        : gridStartX + gridW / 2) -
      ELB_W / 2;
    return { elb, h, desiredX };
  });
  elbInfo.sort(
    (a, b) => a.desiredX - b.desiredX || a.elb.label.localeCompare(b.elb.label),
  );
  const elbCols = Math.min(3, Math.max(1, elbInfo.length));
  const elbMaxH = elbInfo.reduce((max, item) => Math.max(max, item.h), 0);
  const elbRowW = elbCols * ELB_W + (elbCols - 1) * ELB_GAP;
  const elbStartX = contentX + (contentW - elbRowW) / 2;
  const elbRowCount = Math.ceil(elbInfo.length / elbCols);
  elbInfo.forEach((item, index) => {
    const row = Math.floor(index / elbCols);
    const col = index % elbCols;
    placements.set(item.elb.id, {
      x: elbStartX + col * (ELB_W + ELB_GAP),
      y: ingressBodyTop + row * (elbMaxH + 12),
      w: ELB_W,
      h: elbMaxH,
      variant: "elb",
    });
  });
  const elbBottomOffset =
    elbInfo.length > 0
      ? elbRowCount * elbMaxH + (elbRowCount - 1) * 12
      : 0;
  const ingressH =
    elbs.length > 0
      ? Math.max(110, ingressBodyTop + elbBottomOffset + 14 - bandTop)
      : Math.max(110, ingressBodyTop + 8 - bandTop);
  panels.push({
    tone: "ingress",
    x: contentX,
    y: bandTop,
    w: contentW,
    h: ingressH,
    label: "公网入口",
    sublabel: `${elbs.length} ELB · ${eips.length} EIP · ${certs.length} SSL 证书（IP/证书以标签挂载，点击标签看详情）`,
    tags: ingressTagNodes.map((n) => n.id),
  });

  const corridorIngressY = bandTop + ingressH + 24;
  const vpcY = bandTop + ingressH + 48;

  // --- Main VPC / subnet / ECS grid ---
  const vpcHeaderH = 38;
  const subY = vpcY + vpcHeaderH;
  const subHeaderH = 30;
  const gridStartY = subY + subHeaderH + GRID_ROW_GAP;
  const serverRows = Math.ceil(orderedServers.length / GRID_COLS);
  orderedServers.forEach((node, index) => {
    const col = index % GRID_COLS;
    const row = Math.floor(index / GRID_COLS);
    placements.set(node.id, {
      x: gridStartX + col * (SERVER_W + GRID_COL_GAP),
      y: gridStartY + row * (SERVER_H + GRID_ROW_GAP),
      w: SERVER_W,
      h: SERVER_H,
      variant: "server",
    });
  });
  const gridH =
    orderedServers.length > 0
      ? serverRows * SERVER_H + (serverRows - 1) * GRID_ROW_GAP
      : 0;
  const gridBottom = gridStartY + gridH;
  const gridExitBottom = gridBottom + GRID_ROW_GAP;

  // --- Public services / middleware below ECS (inside the same subnet) ---
  const toolBaryX = new Map<string, number>();
  for (const tool of tools) {
    const xs: number[] = [];
    for (const edge of visibleEdges) {
      if (edge.kind !== "uses_middleware" || edge.target !== tool.id) continue;
      const placement = placements.get(edge.source);
      if (placement && placement.variant === "server") {
        xs.push(placement.x + placement.w / 2);
      }
    }
    toolBaryX.set(
      tool.id,
      xs.length > 0
        ? xs.reduce((a, b) => a + b, 0) / xs.length
        : gridStartX + gridW / 2,
    );
  }
  const orderedTools = [...tools].sort((a, b) => {
    const diff = (toolBaryX.get(a.id) ?? 0) - (toolBaryX.get(b.id) ?? 0);
    if (diff !== 0) return diff;
    return a.kind.localeCompare(b.kind) || a.label.localeCompare(b.label);
  });
  const toolsGridTop = gridExitBottom + TOOL_TITLE_H + GRID_ROW_GAP;
  orderedTools.forEach((node, index) => {
    const col = index % TOOL_COLS;
    const row = Math.floor(index / TOOL_COLS);
    placements.set(node.id, {
      x: gridStartX + col * (SERVER_W + GRID_COL_GAP),
      y: toolsGridTop + row * (TOOL_H + GRID_ROW_GAP),
      w: TOOL_W,
      h: TOOL_H,
      variant: "tool",
    });
  });
  const toolRows = Math.ceil(orderedTools.length / TOOL_COLS);
  const toolsGridH =
    orderedTools.length > 0
      ? toolRows * TOOL_H + (toolRows - 1) * GRID_ROW_GAP
      : 0;
  const toolsBottom =
    orderedTools.length > 0 ? toolsGridTop + toolsGridH : gridExitBottom;
  if (orderedTools.length > 0) {
    headings.push({
      x: gridStartX,
      y: gridExitBottom + 10,
      label: `公共服务 / 中间件（${orderedTools.length}）`,
    });
  }

  let footer: FooterBox | null = null;
  let bodyBottom = toolsBottom;
  if (unboundSg.length > 0) {
    const footerTop = toolsBottom + 16;
    const footerH = 24 + Math.ceil(unboundSg.length / 8) * 26 + 6;
    footer = {
      x: gridStartX,
      y: footerTop,
      w: gridW,
      h: footerH,
      sgIds: unboundSg.map((n) => n.id),
    };
    bodyBottom = footerTop + footerH;
  }
  const subnetBottom = bodyBottom + 14;
  const subnetH = Math.max(90, subnetBottom - subY);
  const vpcH = Math.max(150, vpcHeaderH + subnetH + VPC_PAD);
  const vpcBottom = vpcY + vpcH;

  panels.push({
    tone: "vpc",
    x: vpcX,
    y: vpcY,
    w: vpcW,
    h: vpcH,
    label: primaryVpc
      ? `VPC · ${primaryVpc.label}${primaryVpc.sublabel ? ` (${primaryVpc.sublabel})` : ""}`
      : `${mainRegion || "资源"} · 网络与计算`,
    sublabel: `区域 ${mainRegion || "-"} · ${orderedServers.length} ECS · ${orderedTools.length} 中间件/服务`,
    nodeId: primaryVpc?.id,
  });
  panels.push({
    tone: "subnet",
    x: vpcX + VPC_PAD,
    y: subY,
    w: subnetW,
    h: subnetH,
    label: primarySubnet
      ? `子网 · ${primarySubnet.label}${primarySubnet.sublabel ? ` (${primarySubnet.sublabel})` : ""}`
      : "默认子网",
    sublabel: primarySubnets.length > 1 ? `${primarySubnets.length} 个子网` : undefined,
    nodeId: primarySubnet?.id,
  });

  let canvasBottom = vpcBottom;

  // --- Registry config center below main VPC ---
  if (registries.length > 0) {
    const sectionY = canvasBottom + SECTION_GAP;
    const innerX = contentX + 12;
    const innerW = contentW - 24;
    const regCols = 3;
    const regGap = 12;
    const regW = (innerW - (regCols - 1) * regGap) / regCols;
    const registryCardHeight = (registry: TopologyNode) => {
      const servicesList = servicesByRegistry.get(registry.id) ?? [];
      const registryId = registry.id.startsWith("registry:")
        ? registry.id.slice("registry:".length)
        : registry.meta.registry_id ?? registry.id;
      const registryConfigs = configs.filter((c) => c.registry_id === registryId);
      const configRows = Math.min(registryConfigs.length, 6);
      return (
        78 +
        Math.max(servicesList.length, 1) * 28 +
        26 +
        (registryConfigs.length > 0 ? 20 + configRows * 18 : 22) +
        10
      );
    };
    let rowTop = sectionY + 44;
    let bottom = rowTop;
    const rowCount = Math.ceil(registries.length / regCols);
    for (let r = 0; r < rowCount; r++) {
      if (r > 0) rowTop = bottom + 12;
      let rowMaxH = 0;
      registries.slice(r * regCols, (r + 1) * regCols).forEach((registry, col) => {
        const h = registryCardHeight(registry);
        placements.set(registry.id, {
          x: innerX + col * (regW + regGap),
          y: rowTop,
          w: regW,
          h,
          variant: "registry",
        });
        rowMaxH = Math.max(rowMaxH, h);
      });
      bottom = rowTop + rowMaxH;
    }
    const panelH = bottom + 12 - sectionY;
    panels.push({
      tone: "registry",
      x: contentX,
      y: sectionY,
      w: contentW,
      h: panelH,
      label: "注册配置中心",
      sublabel: `${registries.length} 连接 · ${allKind("service").length} 服务`,
    });
    canvasBottom = sectionY + panelH;
  }

  // --- Other (empty) VPCs below registry ---
  if (hasOtherVpcs) {
    const sectionY = canvasBottom + SECTION_GAP;
    const innerX = contentX + 12;
    const innerW = contentW - 24;
    const boxCols = Math.min(3, otherVpcInfos.length);
    const boxGap = 12;
    const boxW = (innerW - (boxCols - 1) * boxGap) / boxCols;
    let rowTop = sectionY + 44;
    let bottom = rowTop;
    for (let start = 0; start < otherVpcInfos.length; start += boxCols) {
      const row = otherVpcInfos.slice(start, start + boxCols);
      const rowH = Math.max(
        ...row.map(
          (info) =>
            78 +
            Math.max(1, info.subnets.length) * 24 +
            (info.nodes.length > 0 ? 24 + info.nodes.length * 24 : 22) +
            14,
        ),
      );
      row.forEach((info, index) => {
        emptyVpcs.push({
          x: innerX + index * (boxW + boxGap),
          y: rowTop,
          w: boxW,
          h: rowH,
          vpc: info.vpc,
          subnets: info.subnets,
          nodes: info.nodes,
        });
      });
      bottom = rowTop + rowH;
      rowTop = bottom + 12;
    }
    const panelH = bottom + 12 - sectionY;
    panels.push({
      tone: "vpc",
      x: contentX,
      y: sectionY,
      w: contentW,
      h: panelH,
      label: "其他 VPC",
      sublabel: `${otherVpcInfos.length} 个 VPC（空或无实例）`,
    });
    canvasBottom = sectionY + panelH;
  }

  // --- Storage & security below (OBS / unbound EVS / unbound HSS) ---
  const orderedStorage = [
    ...allKind("cloud_obs_bucket"),
    ...unboundEvs,
    ...unboundHss,
  ].sort((a, b) => {
    const rank = (kind: string) =>
      kind === "cloud_obs_bucket" ? 0 : kind === "cloud_evs" ? 1 : 2;
    return rank(a.kind) - rank(b.kind) || a.label.localeCompare(b.label);
  });
  if (orderedStorage.length > 0) {
    const sectionY = canvasBottom + SECTION_GAP;
    const innerX = contentX + 12;
    const innerW = contentW - 24;
    const stCols = 5;
    const stGap = 10;
    const stW = (innerW - (stCols - 1) * stGap) / stCols;
    const stH = STORAGE_H;
    let rowTop = sectionY + 44;
    let bottom = rowTop;
    for (let start = 0; start < orderedStorage.length; start += stCols) {
      const row = orderedStorage.slice(start, start + stCols);
      row.forEach((node, index) => {
        placements.set(node.id, {
          x: innerX + index * (stW + stGap),
          y: rowTop,
          w: stW,
          h: stH,
          variant: "storage",
        });
      });
      bottom = rowTop + stH;
      rowTop = bottom + STORAGE_GAP;
    }
    const panelH = bottom + 12 - sectionY;
    panels.push({
      tone: "storage",
      x: contentX,
      y: sectionY,
      w: contentW,
      h: panelH,
      label: "存储与安全",
      sublabel: `${orderedStorage.length} 项资源`,
    });
    canvasBottom = sectionY + panelH;
  }

  if (mainRegion) {
    const regionBottom = canvasBottom + REGION_PAD;
    panels.unshift({
      tone: "region",
      x: regionX,
      y: PAD,
      w: regionW,
      h: regionBottom - PAD,
      label: `区域 ${mainRegion}`,
      sublabel: `${mainNodes.length} 项资源 · ${vpcs.length} 个 VPC`,
    });
    canvasBottom = regionBottom;
  }

  // --- Other regions below, busiest first, each as a full-width band ---
  if (secondaryRegions.length > 0) {
    let y = canvasBottom + 22;
    for (const [region, nodes] of secondaryRegions) {
      const regionVpcNodes = nodes
        .filter((n) => n.kind === "cloud_vpc")
        .sort((a, b) => a.label.localeCompare(b.label));
      const vpcInfos: VpcInfo[] = regionVpcNodes.map((vpc) => {
        const rid = regionResourceId(vpc);
        const regionSubnets = nodes
          .filter((n) => n.kind === "cloud_subnet")
          .filter(
            (s) =>
              s.meta.vpc_id === rid ||
              visibleEdges.some(
                (edge) =>
                  edge.kind === "in_vpc" &&
                  edge.source === s.id &&
                  edge.target === vpc.id,
              ),
          );
        return { vpc, subnets: regionSubnets, nodes: [] };
      });
      const looseNodes = nodes.filter(
        (n) =>
          n.kind !== "cloud_vpc" &&
          n.kind !== "cloud_subnet" &&
          !HIDDEN_KINDS.has(n.kind),
      );
      const vpcRows = Math.max(1, Math.ceil(vpcInfos.length / 3));
      const maxSubnets = vpcInfos.reduce(
        (max, info) => Math.max(max, info.subnets.length),
        0,
      );
      const looseH =
        looseNodes.length > 0
          ? 24 + Math.ceil(looseNodes.length / 6) * 22
          : 0;
      const h = Math.max(
        64,
        40 + vpcRows * (66 + maxSubnets * 18) + looseH + 10,
      );
      secondary.push({
        region,
        vpcs: vpcInfos,
        looseNodes,
        x: PAD,
        y,
        w: regionW,
        h,
      });
      y += h + 12;
    }
    canvasBottom = y - 12;
  }

  const route: LayoutRoute = {
    corridorIngressY,
    gridStartX,
    gridStartY,
    gridCols: GRID_COLS,
    gridRows: serverRows,
    serverW: SERVER_W,
    serverH: SERVER_H,
    colGap: GRID_COL_GAP,
    rowGap: GRID_ROW_GAP,
    gutters: gutterXs,
    toolsGridTop,
    toolCols: TOOL_COLS,
    toolW: TOOL_W,
    toolH: TOOL_H,
    toolRowGap: GRID_ROW_GAP,
  };

  return {
    width: Math.max(960, PAD * 2 + regionW),
    height: Math.max(360, canvasBottom + PAD),
    placements,
    panels,
    secondary,
    emptyVpcs,
    footer,
    embedded,
    servicesByRegistry,
    mainRegion,
    headings,
    route,
  };
}
