// Invitation fragments stay in memory. Only a deliberate click can request a
// personal ZIP. Registration still happens exclusively inside the installer.
const invite = location.hash.slice(1);
if (invite) history.replaceState(null, "", location.pathname);
window.addEventListener("hashchange", () => {
  if (location.hash) location.reload();
});

const element = <T extends HTMLElement = HTMLElement>(id: string) =>
  document.getElementById(id) as T;
const scheme = matchMedia("(prefers-color-scheme: dark)");
const theme = () => document.documentElement.classList.toggle("dark", scheme.matches);
theme();
scheme.addEventListener("change", theme);
if (/^(Mac|Linux)/i.test(navigator.platform) && !/Android/i.test(navigator.userAgent)) {
  element<HTMLInputElement>("unix").checked = true;
}

const shared = element<HTMLAnchorElement>("download");
const personal = element<HTMLButtonElement>("personal");
const feedback = element("feedback");
const action = element("action");
const privacy = element("privacy");

function unavailable(expired: boolean) {
  element("heading").textContent = expired ? "邀请已失效" : "邀请链接不完整";
  element("lead").textContent = expired
    ? "这份邀请已过期、撤销或使用过。首次加入请联系管理员重新邀请。"
    : "请重新打开管理员发来的完整邀请链接。";
  for (const item of [shared, personal, feedback, privacy, element("version"), element("setup")]) {
    item.hidden = true;
  }
  const back = element("return");
  back.hidden = false;
  if (expired) back.focus();
}

async function downloadPersonal() {
  if (personal.disabled) return;
  personal.disabled = true;
  personal.setAttribute("aria-busy", "true");
  action.textContent = "正在准备邀请包…";
  feedback.textContent = "";
  feedback.removeAttribute("data-error");
  try {
    const response = await fetch(shared.href, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ invite }),
      cache: "no-store",
      redirect: "error",
      credentials: "omit",
    });
    if (response.status === 410) return unavailable(true);
    if (!response.ok || response.headers.get("content-type") !== "application/zip") throw Error();
    const blob = await response.blob();
    if (!blob.size) throw Error();
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = "CoLib-invite.zip";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
    action.textContent = "再次下载邀请包";
    feedback.textContent = "已请求下载。运行安装器后才会激活账号。";
  } catch {
    feedback.setAttribute("data-error", "");
    feedback.textContent = "下载未完成。请检查网络后重试。";
    action.textContent = "重新下载邀请包";
  } finally {
    personal.removeAttribute("aria-busy");
    personal.disabled = false;
  }
}

if (invite) {
  const member = /^clj_([a-z0-9_-]{1,32})_[0-9a-f]{48}$/.exec(invite)?.[1];
  if (!member) unavailable(false);
  else {
    shared.hidden = true;
    personal.hidden = false;
    element("heading").textContent = "欢迎加入共学小组";
    element("lead").textContent =
      `@${member}，运行安装器即可激活账号。邀请自发出起 24 小时内有效。`;
    privacy.querySelector("span")!.textContent =
      "邀请包仅供你本人使用，请勿转发。安装完成后可以删除。";
    element("filename").textContent = "CoLib-invite.zip";
    personal.addEventListener("click", downloadPersonal);
  }
}

for (const button of document.querySelectorAll<HTMLButtonElement>("[data-copy]")) {
  const code = button.previousElementSibling!;
  const status = element("copy-status");
  let timer: number;
  button.addEventListener("click", async () => {
    clearTimeout(timer);
    try {
      await navigator.clipboard.writeText(code.textContent!);
      button.dataset.copied = "";
      status.textContent = "已复制";
    } catch {
      const selection = getSelection();
      selection?.selectAllChildren(code);
      status.textContent = "请手动复制选中的文字";
    }
    timer = window.setTimeout(() => {
      delete button.dataset.copied;
      status.textContent = "";
    }, 2000);
  });
}

export {};
