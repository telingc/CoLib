import type { App } from "@modelcontextprotocol/ext-apps";
import type { Format } from "./library";

interface Ticket {
  base: string;
  grant: string;
  max: number;
}
export type Authorize = () => Promise<Ticket>;
const validGrant = (x: unknown): x is string => typeof x === "string" && /^[0-9a-f]{64}$/.test(x);

export async function authorize(app: App, page = false): Promise<Ticket> {
  const result = await app.callServerTool({ name: "app_upload", arguments: { page } });
  const base = result._meta?.upload_base;
  const grant = result._meta?.upload_grant;
  const max = (result.structuredContent as { max_bytes?: number } | undefined)?.max_bytes;
  if (result.isError || typeof base !== "string" || !validGrant(grant) || typeof max !== "number") {
    throw new Error("无法获取上传权限，请检查连接或重新打开图书馆。");
  }
  const url = new URL(base);
  if (
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    !(
      url.protocol === "https:" ||
      (url.protocol === "http:" && ["127.0.0.1", "localhost", "[::1]"].includes(url.hostname))
    )
  ) {
    throw new Error("上传地址无效。");
  }
  return { base: base.replace(/\/+$/, ""), grant, max };
}

export async function exchangePage() {
  const grant = location.hash.slice(1);
  history.replaceState(null, "", location.pathname);
  const base = location.origin + location.pathname.replace(/\/upload\/?$/, "");
  if (!validGrant(grant)) throw new Error("缺少一次性上传授权，请从图书馆重新打开。");
  const response = await fetch(base + "/api/upload/grant", {
    method: "POST",
    credentials: "omit",
    redirect: "error",
    cache: "no-store",
    headers: { "x-colib-grant": grant },
  });
  if (response.status === 429) throw new Error("打开的上传页面过多，请稍后从图书馆重新打开。");
  if (!response.ok) throw new Error("此上传链接已使用或过期，请从图书馆重新打开。");
  const data: { grants: string[]; member: string; max_bytes: number } = await response.json();
  if (
    !Array.isArray(data.grants) ||
    !data.grants.every(validGrant) ||
    !data.member ||
    !(data.max_bytes > 0)
  ) {
    throw new Error("上传授权无效。");
  }
  return {
    member: data.member,
    max: data.max_bytes,
    count: data.grants.length,
    ticket: async () => {
      const grant = data.grants.shift();
      if (!grant) throw new Error("本页上传次数已用完，请从图书馆重新打开。");
      return { base, grant, max: data.max_bytes };
    },
  };
}

export async function postPdf(
  item: { file: File; title: string; kind: Format },
  ticket: Authorize,
  signal: AbortSignal,
  progress: (n: number) => void,
) {
  const ticketInfo = await ticket();
  if (item.file.size > ticketInfo.max)
    throw new Error("超出单份大小限制（" + Math.ceil(ticketInfo.max / 1048576) + " MB）。");
  if (signal.aborted) throw new Error("已停止");
  const body = new FormData();
  body.append("title", item.title.trim());
  body.append("kind", item.kind);
  body.append("file", item.file);
  return new Promise<number>((resolve, reject) => {
    // Multipart streams directly to the PDF endpoint. Keep bytes and the
    // one-use capability out of the MCP transcript and URL query string.
    const xhr = new XMLHttpRequest();
    xhr.open("POST", ticketInfo.base + "/api/upload/pdf");
    xhr.responseType = "json";
    xhr.setRequestHeader("x-colib-grant", ticketInfo.grant);
    xhr.upload.onprogress = (event) => {
      if (event.lengthComputable) progress(Math.floor((event.loaded * 100) / event.total));
    };
    const abort = () => xhr.abort();
    signal.addEventListener("abort", abort, { once: true });
    xhr.onloadend = () => signal.removeEventListener("abort", abort);
    xhr.onabort = () => reject(new Error("已停止，请先核对馆藏再重试。"));
    xhr.onerror = () => reject(new Error("连接中断或宿主限制了上传，请核对馆藏后重试。"));
    xhr.onload = () => {
      if (xhr.status === 201 && xhr.response?.status === "cataloged") {
        resolve(xhr.response.page_count);
        return;
      }
      const errors: Record<number, string> = {
        400: "请确认文件为完整、可读取的 PDF。",
        401: "授权已过期，请重新打开上传窗口。",
        409: "馆藏中已有同名资料。请更改书名后重试，原件已保留。",
        413: "文件过大，已超过上传限制。",
        429: "已达到提交上限，请稍后重试。",
      };
      reject(new Error(errors[xhr.status] ?? "未收到编目回执，请核对馆藏后重试。"));
    };
    xhr.send(body);
  });
}
