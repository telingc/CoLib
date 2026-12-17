// Invitation fragments stay in memory. Only a deliberate click can request a
// private download. Registration still happens exclusively inside the installer.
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
const welcome = element("welcome");
const windows = element<HTMLInputElement>("windows");
const hasSetup = document.documentElement.dataset.windows === "1";
const invitation = /^clj_([a-z0-9_-]{1,32})_[0-9a-f]{48}$/;
const challenge = /^pair_([a-f0-9]{64})$/.exec(invite)?.[1];

function choosePackage() {
  const exe = hasSetup && windows.checked;
  shared.download = exe ? "CoLib-Setup.exe" : "CoLib.zip";
  shared.href = "./install/" + shared.download;
  element("exe-steps").hidden = !exe;
  element("zip-steps").hidden = exe;
  feedback.textContent = "";
}
document
  .querySelectorAll('[name="system"]')
  .forEach((input) => input.addEventListener("change", choosePackage));
choosePackage();

function greet(member: string) {
  welcome.hidden = false;
  welcome.textContent = "Welcome, @" + member;
}
function unavailable(expired: boolean) {
  element("heading").textContent = expired ? "邀请已失效" : "邀请链接不完整";
  element("lead").textContent = expired
    ? "这份邀请已过期、撤销或使用过。请联系管理员重新邀请。"
    : "请重新打开管理员发来的完整邀请链接。";
  for (const item of [
    shared,
    personal,
    feedback,
    welcome,
    element("pair"),
    element("version"),
    element("setup"),
  ]) {
    item.hidden = true;
  }
  const back = element("return");
  back.hidden = false;
  if (expired) back.focus();
}

async function post(path: string, data: Record<string, string>) {
  return fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(data),
    cache: "no-store",
    redirect: "error",
    credentials: "same-origin",
  });
}
async function downloadPersonal() {
  if (personal.disabled) return;
  personal.disabled = true;
  personal.setAttribute("aria-busy", "true");
  action.textContent = "正在准备…";
  feedback.textContent = "";
  feedback.removeAttribute("data-error");
  try {
    const exe = hasSetup && windows.checked;
    const response = exe
      ? await post("./api/pair", { action: "remember", invite })
      : await post("./install/CoLib.zip", { invite });
    if (response.status === 410) return unavailable(true);
    if (!response.ok) throw Error();
    const link = document.createElement("a");
    if (exe) {
      if (!(await response.json()).ready) throw Error();
      link.href = "./install/CoLib-Setup.exe";
      link.download = "CoLib-Setup.exe";
    } else {
      if (response.headers.get("content-type") !== "application/zip") throw Error();
      const blob = await response.blob();
      if (!blob.size) throw Error();
      link.href = URL.createObjectURL(blob);
      link.download = "CoLib-invite.zip";
      setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
    }
    link.click();
    feedback.textContent = exe
      ? "请运行安装器，在浏览器中核对配对码。"
      : "私人邀请包仅供本人使用，运行安装器后才会激活。";
  } catch {
    feedback.setAttribute("data-error", "");
    feedback.textContent = "下载未完成。请检查网络后重试。";
  } finally {
    action.textContent = "Join now";
    personal.removeAttribute("aria-busy");
    personal.disabled = false;
  }
}

async function pairDevice(code: string) {
  shared.hidden = element("setup").hidden = true;
  element("pair").hidden = false;
  const input = element<HTMLInputElement>("private-link");
  const recover = element<HTMLButtonElement>("recover");
  const approve = element<HTMLButtonElement>("approve");
  // The display code is public. Only the installer holds the independent
  // preimage that will authorise the actual local credential exchange.
  element("digits").textContent = code
    .slice(0, 8)
    .toUpperCase()
    .replace(/^(.{4})/, "$1 ");
  let member = "";
  async function inspect() {
    const response = await post("./api/pair", { action: "inspect" });
    if (!response.ok) throw Error();
    const data = await response.json();
    if (!/^[a-z0-9_-]{1,32}$/.test(data.member_id)) throw Error();
    member = data.member_id;
    greet(member);
    element("replace").hidden = data.kind !== "replace";
    element("pair-recover").hidden = true;
    element("pair-check").hidden = false;
    feedback.textContent = "";
  }
  recover.onclick = async () => {
    const secret = input.value.trim();
    input.value = "";
    const base = new URL("./join#", location.href).href;
    if (!secret.startsWith(base) || !invitation.test(secret.slice(base.length))) {
      feedback.textContent = "请使用本组的完整私人邀请链接。";
      return;
    }
    recover.disabled = true;
    try {
      const res = await post("./api/pair", {
        action: "remember",
        invite: secret.slice(base.length),
      });
      if (res.status === 410) return unavailable(true);
      if (!res.ok) throw Error();
      await inspect();
    } catch {
      feedback.textContent = "无法核对邀请。请检查网络及浏览器 Cookie 设置。";
    } finally {
      recover.disabled = false;
    }
  };
  approve.onclick = async () => {
    approve.disabled = true;
    try {
      const response = await post("./api/pair", {
        action: "approve",
        challenge: code,
        member_id: member,
      });
      if (response.status === 410) return unavailable(true);
      if (!response.ok || !(await response.json()).approved) throw Error();
      element("pair-check").hidden = true;
      feedback.textContent = "配对已确认。请回到本机安装器查看安装结果。";
    } catch {
      feedback.textContent = "确认未完成，请检查网络后重试。";
      approve.disabled = false;
    }
  };
  try {
    await inspect();
  } catch {
    element("pair-recover").hidden = false;
  }
}

if (challenge) void pairDevice(challenge);
else if (invite) {
  const member = invitation.exec(invite)?.[1];
  if (!member) unavailable(false);
  else {
    shared.hidden = true;
    personal.hidden = false;
    greet(member);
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
