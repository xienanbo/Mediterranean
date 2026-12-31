import { describe, expect, it } from "vitest";
import {
  displayNamespace,
  formatBps,
  formatKb,
  maskAccessKeyId,
  parseRegions,
  parseTags,
  truncate,
} from "./format";

describe("lib/format", () => {
  it("truncates long text with ellipsis", () => {
    expect(truncate("abcdef", 4)).toBe("abc…");
    expect(truncate("abcd", 4)).toBe("abcd");
  });

  it("formats bandwidth in B/s, KB/s and MB/s", () => {
    expect(formatBps(null)).toBe("-");
    expect(formatBps(512)).toBe("512 B/s");
    expect(formatBps(2048)).toBe("2.0 KB/s");
    expect(formatBps(2 * 1024 * 1024)).toBe("2.00 MB/s");
  });

  it("formats KB into GB/TB", () => {
    expect(formatKb(undefined)).toBe("-");
    expect(formatKb(1024)).toBe("1.0 GB");
    expect(formatKb(2 * 1024 * 1024)).toBe("2.0 TB");
  });

  it("parses comma separated regions and tags", () => {
    expect(parseRegions("cn-hangzhou, cn-beijing,")).toEqual(["cn-hangzhou", "cn-beijing"]);
    expect(parseTags(" prod, core ")).toEqual(["prod", "core"]);
  });

  it("masks access keys and displays empty namespace as public", () => {
    expect(maskAccessKeyId("AK1234567890")).toBe("AK12****7890");
    expect(maskAccessKeyId("short")).toBe("short");
    expect(displayNamespace("")).toBe("public");
    expect(displayNamespace(" dev ")).toBe(" dev ");
  });
});
