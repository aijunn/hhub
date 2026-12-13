import { describe, expect, it } from "vitest";
import { formatLanUrl, normalizeLanPort } from "./lan";

describe("normalizeLanPort", () => {
  it("accepts unprivileged ports", () => {
    expect(normalizeLanPort("7788")).toEqual({ ok: true, port: 7788 });
    expect(normalizeLanPort(65535)).toEqual({ ok: true, port: 65535 });
    expect(normalizeLanPort(" 8080 ")).toEqual({ ok: true, port: 8080 });
  });

  it("rejects empty, non-numeric, and privileged ports", () => {
    expect(normalizeLanPort("")).toEqual({ ok: false, error: "请输入端口号" });
    expect(normalizeLanPort("abc")).toEqual({
      ok: false,
      error: "端口必须是数字",
    });
    expect(normalizeLanPort("12.5")).toEqual({
      ok: false,
      error: "端口必须是数字",
    });
    expect(normalizeLanPort("80")).toEqual({
      ok: false,
      error: "端口需在 1024-65535 之间",
    });
    expect(normalizeLanPort("70000")).toEqual({
      ok: false,
      error: "端口需在 1024-65535 之间",
    });
  });
});

describe("formatLanUrl", () => {
  it("builds an http url for IPv4 addresses", () => {
    expect(formatLanUrl("192.168.1.5", 7788)).toBe("http://192.168.1.5:7788");
  });

  it("falls back to loopback for empty addresses", () => {
    expect(formatLanUrl("  ", 7788)).toBe("http://127.0.0.1:7788");
  });

  it("brackets IPv6 addresses", () => {
    expect(formatLanUrl("fe80::1", 7788)).toBe("http://[fe80::1]:7788");
    expect(formatLanUrl("[fe80::1]", 7788)).toBe("http://[fe80::1]:7788");
  });
});
