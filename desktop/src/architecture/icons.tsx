import { KIND_COLOR } from "./constants";
import type { TopologyNode } from "./types";

// ---------------------------------------------------------------------------
// Icons (inline SVG pictograms; brand-tinted tile background)
// ---------------------------------------------------------------------------

export function NodeIcon({ kind, size = 18 }: { kind: string; size?: number }) {
  const common = {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.7,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
  };
  switch (kind) {
    case "cloud_instance":
    case "host":
      return (
        <svg {...common}>
          <rect x="3" y="4" width="18" height="12" rx="2" />
          <path d="M8 20h8M12 16v4M7 8h3M7 11h6" />
        </svg>
      );
    case "cloud_elb":
      return (
        <svg {...common}>
          <path d="M12 3v5M5 21v-4M19 21v-4M12 8l-7 9M12 8l7 9" />
          <circle cx="12" cy="3" r="1.5" />
          <circle cx="5" cy="21" r="1.5" />
          <circle cx="19" cy="21" r="1.5" />
        </svg>
      );
    case "cloud_listener":
      return (
        <svg {...common}>
          <path d="M4 12h16M7 8v8M17 8v8" />
          <rect x="3" y="7" width="4" height="10" rx="1" />
          <rect x="17" y="7" width="4" height="10" rx="1" />
        </svg>
      );
    case "cloud_eip":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="9" />
          <path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18" />
        </svg>
      );
    case "cloud_bandwidth":
      return (
        <svg {...common}>
          <path d="M4 17a8 8 0 1116 0" />
          <path d="M12 14l4-4" />
          <circle cx="12" cy="14" r="1.5" />
        </svg>
      );
    case "cloud_certificate":
      return (
        <svg {...common}>
          <circle cx="12" cy="9" r="5" />
          <path d="M8.5 13.5L7 21l5-2.5L17 21l-1.5-7.5" />
        </svg>
      );
    case "cloud_evs":
      return (
        <svg {...common}>
          <rect x="4" y="4" width="16" height="16" rx="2" />
          <circle cx="12" cy="12" r="3" />
          <path d="M12 9v6M9 12h6" />
        </svg>
      );
    case "cloud_hss_host":
    case "cloud_security_group":
      return (
        <svg {...common}>
          <path d="M12 3l7 3v5c0 5-3.2 8.2-7 10-3.8-1.8-7-5-7-10V6l7-3z" />
          <path d="M9 12l2 2 4-4" />
        </svg>
      );
    case "cloud_rds":
      return (
        <svg {...common}>
          <ellipse cx="12" cy="6" rx="7" ry="3" />
          <path d="M5 6v6c0 1.7 3.1 3 7 3s7-1.3 7-3V6" />
          <path d="M5 12v6c0 1.7 3.1 3 7 3s7-1.3 7-3v-6" />
        </svg>
      );
    case "cloud_dcs":
    case "cloud_dcs_node":
      return (
        <svg {...common}>
          <path d="M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3z" />
          <path d="M12 12l8-4.5M12 12L4 7.5M12 12v9" />
        </svg>
      );
    case "cloud_rocketmq":
      return (
        <svg {...common}>
          <path d="M12 3c3 3 5 5.4 5 8.6A5 5 0 017 11.6C7 8.4 9 6 12 3z" />
          <path d="M12 21c-2.6 0-4.5-1.9-4.5-4.2 0-1.7 1-3 2.3-4.3.6 1.8 1.7 2.5 2.2 2.5.7-1 1.1-2.2 1.1-3.2 1.7 1.5 3.4 3.1 3.4 5 0 2.3-1.9 4.2-4.5 4.2z" />
        </svg>
      );
    case "cloud_smn_topic":
      return (
        <svg {...common}>
          <path d="M4 10v4h3l6 4V6l-6 4H4z" />
          <path d="M16 9c1.4 1 1.4 5 0 6M19 7c2.7 2 2.7 8 0 10" />
        </svg>
      );
    case "cloud_obs_bucket":
      return (
        <svg {...common}>
          <path d="M4 7h16l-1.5 12h-13L4 7z" />
          <path d="M7 7V5a2 2 0 012-2h6a2 2 0 012 2v2" />
        </svg>
      );
    case "cloud_kms_key":
    case "cloud_keypair":
      return (
        <svg {...common}>
          <circle cx="8" cy="15" r="4" />
          <path d="M11 12l9-9M17 6l2 2M14 9l2 2" />
        </svg>
      );
    case "registry":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="8.5" />
          <path d="M8 16V8l8 8V8" />
        </svg>
      );
    case "service":
      return (
        <svg {...common}>
          <path d="M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3z" />
          <path d="M8 12h8M12 8v8" />
        </svg>
      );
    case "service_instance":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="7" />
          <circle cx="12" cy="12" r="2.5" />
        </svg>
      );
    default:
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="8" />
          <path d="M12 8v4l3 2" />
        </svg>
      );
  }
}

export function iconTone(node: TopologyNode): { bg: string; fg: string } {
  const provider = node.meta.provider;
  if (node.kind === "cloud_instance") {
    if (provider === "huawei") return { bg: "#3b1620", fg: "#fda4af" };
    if (provider === "aliyun") return { bg: "#3a240f", fg: "#fdba74" };
    if (provider === "tencent") return { bg: "#102a4a", fg: "#93c5fd" };
    return { bg: "#172033", fg: "#93c5fd" };
  }
  if (node.kind === "registry") return { bg: "#2b1a3d", fg: "#d8b4fe" };
  if (node.kind === "cloud_dcs" || node.kind === "cloud_dcs_node")
    return { bg: "#3a121c", fg: "#fda4af" };
  if (node.kind === "cloud_rds") return { bg: "#12291b", fg: "#86efac" };
  if (node.kind === "cloud_rocketmq") return { bg: "#351a0a", fg: "#fdba74" };
  if (node.kind === "cloud_obs_bucket") return { bg: "#1a2533", fg: "#cbd5e1" };
  if (node.kind === "cloud_hss_host" || node.kind === "cloud_security_group")
    return { bg: "#3a1717", fg: "#fca5a5" };
  if (node.kind === "host") return { bg: "#0d2b22", fg: "#6ee7b7" };
  const color = KIND_COLOR[node.kind] ?? { fill: "#1a2430", stroke: "#94a3b8" };
  return { bg: color.fill, fg: color.stroke };
}

export function providerBadge(node: TopologyNode): string | null {
  if (node.meta.provider === "huawei") return "HUAWEI CLOUD";
  if (node.meta.provider === "aliyun") return "ALIYUN";
  if (node.meta.provider === "tencent") return "TENCENT CLOUD";
  if (node.kind === "registry" && node.meta.provider === "nacos") return "NACOS";
  return null;
}
