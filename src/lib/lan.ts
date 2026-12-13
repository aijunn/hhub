export type LanPortValidation =
  | { ok: true; port: number }
  | { ok: false; error: string };

export function normalizeLanPort(value: string | number): LanPortValidation {
  const text = String(value).trim();
  if (!text) {
    return { ok: false, error: "请输入端口号" };
  }
  if (!/^\d+$/.test(text)) {
    return { ok: false, error: "端口必须是数字" };
  }

  const port = Number(text);
  if (port < 1024 || port > 65535) {
    return { ok: false, error: "端口需在 1024-65535 之间" };
  }

  return { ok: true, port };
}

export function formatLanUrl(ip: string, port: number) {
  const host = ip.trim() || "127.0.0.1";
  const wrapped = host.includes(":") && !host.startsWith("[") ? `[${host}]` : host;
  return `http://${wrapped}:${port}`;
}
