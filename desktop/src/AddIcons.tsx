import alibabacloudIcon from "./assets/product-icons/alibabacloud.svg";
import feishuIcon from "./assets/product-icons/feishu.svg";
import gitlabIcon from "./assets/product-icons/gitlab.svg";
import huaweicloudIcon from "./assets/product-icons/huaweicloud.svg";
import jenkinsIcon from "./assets/product-icons/jenkins.svg";
import nacosIcon from "./assets/product-icons/nacos.png";
import tencentcloudIcon from "./assets/product-icons/tencentcloud.svg";

const PRODUCT_ICONS: Record<string, string> = {
  aliyun: alibabacloudIcon,
  huawei: huaweicloudIcon,
  tencent: tencentcloudIcon,
  nacos: nacosIcon,
  git: gitlabIcon,
  jenkins: jenkinsIcon,
  feishu: feishuIcon,
};

function HostGlyph() {
  return (
    <svg
      viewBox="0 0 24 24"
      className="h-full w-full"
      fill="none"
      stroke="#0f766e"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <polyline points="4 17 10 11 4 5" />
      <line x1="12" x2="20" y1="19" y2="19" />
    </svg>
  );
}

function WebhookGlyph() {
  return (
    <svg
      viewBox="0 0 24 24"
      className="h-full w-full"
      fill="none"
      stroke="#db2777"
      strokeWidth="1.9"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M18 16.98h-5.99c-1.1 0-1.95.94-2.48 1.9A4 4 0 0 1 2 17c.01-.7.2-1.4.57-2" />
      <path d="m6 17 3.13-5.78c.53-.97.1-2.18-.5-3.1a4 4 0 1 1 6.89-4.06" />
      <path d="m12 6 3.13 5.73C15.66 12.7 16.9 13 18 13a4 4 0 0 1 0 8" />
    </svg>
  );
}

function AlertGlyph() {
  return (
    <svg
      viewBox="0 0 24 24"
      className="h-full w-full"
      fill="none"
      stroke="#d97706"
      strokeWidth="1.9"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9" />
      <path d="M10.3 21a1.94 1.94 0 0 0 3.4 0" />
    </svg>
  );
}

export function AddItemIcon({
  itemKey,
  size = "md",
}: {
  itemKey: string;
  size?: "xs" | "sm" | "md";
}) {
  const tile =
    size === "xs"
      ? "h-5 w-5 rounded-md p-0.5"
      : size === "sm"
        ? "h-7 w-7 p-1"
        : "h-11 w-11 p-1.5";
  const iconUrl = PRODUCT_ICONS[itemKey];
  let content;
  if (iconUrl) {
    content = (
      <img
        src={iconUrl}
        alt=""
        draggable={false}
        className="h-full w-full object-contain"
      />
    );
  } else if (itemKey === "host") {
    content = <HostGlyph />;
  } else if (itemKey === "webhook") {
    content = <WebhookGlyph />;
  } else {
    content = <AlertGlyph />;
  }
  return (
    <span
      className={`flex shrink-0 items-center justify-center overflow-hidden rounded-lg bg-white shadow-sm ring-1 ring-black/20 ${tile}`}
    >
      {content}
    </span>
  );
}
