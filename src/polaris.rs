/// Self-contained Shopify Polaris 380px MCP App (SEP-1865 `ui://colib/panel.html`)
/// Zero gray explanatory prose; communicates with host over `window.parent.postMessage`.
pub fn render_mcp_panel_html() -> &'static str {
    r#"<!DOCTYPE html>
<html lang="zh-CN" data-theme="light">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>CoLib</title>
  <style>
    :root, [data-theme="light"] {
      color-scheme: light;
      --p-bg: #f1f1f1;
      --p-surface: #ffffff;
      --p-surface-2: #f7f7f7;
      --p-fill-2: #e3e3e3;
      --p-text: #303030;
      --p-muted: #616161;
      --p-border: #e3e3e3;
      --p-interactive: #005bd3;
      --p-primary: #303030;
      --p-primary-fg: #ffffff;
      --p-danger: #c70a24;
      --heatmap-empty: #e8e8e8;
      --p-shadow: 0 1px 0 rgba(26,26,26,0.07), 0 1px 3px rgba(0,0,0,0.05), inset 0 0 0 1px rgba(0,0,0,0.06);
    }
    [data-theme="dark"] {
      color-scheme: dark;
      --p-bg: #111213;
      --p-surface: #1c1e21;
      --p-surface-2: #26292d;
      --p-fill-2: #2f3338;
      --p-text: #e3e5e8;
      --p-muted: #9ca3af;
      --p-border: #30343a;
      --p-interactive: #60a5fa;
      --p-primary: #e3e5e8;
      --p-primary-fg: #111213;
      --p-danger: #f87171;
      --heatmap-empty: #2a2e33;
      --p-shadow: 0 1px 2px rgba(0,0,0,0.35), inset 0 0 0 1px rgba(255,255,255,0.08);
    }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      padding: 8px;
      background: var(--p-bg);
      color: var(--p-text);
      font-family: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans SC", sans-serif;
      font-size: 13px;
      line-height: 1.45;
      -webkit-font-smoothing: antialiased;
    }
    .mono { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }
    button { font: inherit; color: inherit; cursor: pointer; }
    [hidden] { display: none !important; }
    .panel {
      width: 100%;
      max-width: 380px;
      margin: 0 auto;
      border-radius: 12px;
      background: var(--p-surface);
      box-shadow: var(--p-shadow);
      overflow: hidden;
    }
    .head {
      padding: 11px 14px;
      border-bottom: 1px solid var(--p-border);
      display: flex;
      justify-content: space-between;
      align-items: center;
    }
    .title { font-size: 14px; font-weight: 700; }
    .pulse {
      font-size: 11px;
      font-weight: 600;
      padding: 2px 9px;
      border-radius: 999px;
      background: var(--p-surface-2);
    }
    .sec { padding: 12px 14px; border-top: 1px solid var(--p-border); }
    .sec:first-of-type { border-top: 0; }
    .dots { display: flex; flex-wrap: wrap; gap: 5px; margin-bottom: 8px; }
    .pill {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 3px 8px;
      border-radius: 999px;
      border: 0;
      background: var(--p-surface-2);
      font-size: 11px;
      font-weight: 500;
    }
    .pill.is-active { background: var(--p-primary); color: var(--p-primary-fg); font-weight: 600; }
    .dot { width: 8px; height: 8px; border-radius: 50%; display: inline-block; flex-shrink: 0; }
    .hm-weeks { display: flex; gap: 4px; }
    .hm-col { display: grid; grid-template-rows: repeat(7, 18px); gap: 4px; }
    .cell {
      width: 18px;
      height: 18px;
      padding: 0;
      border: 0;
      border-radius: 4px;
    }
    .cell.is-selected { outline: 2px solid var(--p-text); outline-offset: 1px; }
    .cell.is-dimmed { opacity: 0.2; }
    .day-line {
      margin-top: 8px;
      padding: 6px 10px;
      border-radius: 8px;
      background: var(--p-surface-2);
      font-size: 11px;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .b-row { display: flex; align-items: center; gap: 6px; padding: 4px 0; }
    .b-id {
      font-size: 11px;
      font-weight: 600;
      padding: 1px 6px;
      border-radius: 6px;
      background: var(--p-surface-2);
      flex-shrink: 0;
    }
    .b-title { font-size: 12px; flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .act-btn {
      padding: 3px 9px;
      border-radius: 8px;
      border: 0;
      background: var(--p-surface-2);
      font-size: 11px;
      font-weight: 600;
      color: var(--p-interactive);
      flex-shrink: 0;
    }
    .act-btn:hover { background: var(--p-fill-2); }
    .act-btn.is-danger { color: var(--p-danger); }
    .foot {
      padding: 10px 14px;
      background: var(--p-surface-2);
      border-top: 1px solid var(--p-border);
      display: grid;
      gap: 6px;
      font-size: 11px;
    }
    .foot-row { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
    .foot-text { min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  </style>
</head>
<body>
  <div class="panel">
    <div class="head">
      <span class="title">CoLib</span>
      <span id="pulse" class="pulse mono">0 人 · 0d</span>
    </div>
    <div class="sec">
      <div id="dots" class="dots"></div>
      <div id="hm"></div>
      <div id="day-line" class="day-line"></div>
    </div>
    <div class="sec">
      <div id="bounties"></div>
    </div>
    <div class="foot">
      <div class="foot-row">
        <span id="book-text" class="foot-text">图书馆：暂无</span>
        <button type="button" id="book-btn" class="act-btn" hidden>精读下一章</button>
      </div>
      <div class="foot-row">
        <span id="receipt-text" class="foot-text">回执：暂无</span>
        <button type="button" id="revert-btn" class="act-btn is-danger" hidden>回滚</button>
      </div>
    </div>
  </div>
  <script>
    (function () {
      var state = { theme: 'light', filterMemberId: null, selectedDate: null, data: null };
      var rpcSeq = 1;
      var initReqId = null;
      var hostInitialized = false;

      function esc(s) {
        return String(s == null ? '' : s)
          .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
      }

      function sendHost(method, params) {
        var id = rpcSeq++;
        try {
          window.parent.postMessage({ jsonrpc: '2.0', id: id, method: method, params: params || {} }, '*');
        } catch (e) {}
        return id;
      }

      function distinctMembersCount(entries) {
        var seen = {};
        (entries || []).forEach(function (e) { if (e && e.member_id) seen[e.member_id] = true; });
        return Object.keys(seen).length;
      }

      function sendNotify(method, params) {
        try {
          window.parent.postMessage({ jsonrpc: '2.0', method: method, params: params || {} }, '*');
        } catch (e) {}
      }

      function buildBg(ids, mMap) {
        if (!ids || ids.length === 0) return 'var(--heatmap-empty)';
        var cols = [];
        ids.forEach(function (id) {
          var m = mMap[id];
          if (!m) return;
          var c = state.theme === 'dark' ? m.dark_color : m.light_color;
          if (cols.indexOf(c) === -1) cols.push(c);
        });
        if (cols.length === 0) return 'var(--heatmap-empty)';
        if (cols.length === 1) return cols[0];
        var stops = [];
        for (var i = 0; i < cols.length; i++) {
          stops.push(cols[i] + ' ' + ((i / cols.length) * 100).toFixed(2) + '% ' + (((i + 1) / cols.length) * 100).toFixed(2) + '%');
        }
        return 'linear-gradient(135deg, ' + stops.join(', ') + ')';
      }

      function render() {
        document.documentElement.setAttribute('data-theme', state.theme);
        var d = state.data;
        if (!d) return;
        var mMap = {};
        (d.members || []).forEach(function (m) { mMap[m.id] = m; });
        var hm = (d.heatmap || []).slice(-98);
        if (!state.selectedDate && hm.length) state.selectedDate = d.today || hm[hm.length - 1].date;
        var todayDay = hm.length ? hm[hm.length - 1] : null;
        var todayCount = todayDay ? distinctMembersCount(todayDay.entries) : 0;
        document.getElementById('pulse').textContent = '今日 ' + todayCount + ' 人 · ' + (d.streak || 0) + 'd';

        var dotsHtml = '<button type="button" class="pill' + (state.filterMemberId === null ? ' is-active' : '') + '" data-member="all">全部</button>';
        (d.members || []).forEach(function (m) {
          var col = state.theme === 'dark' ? m.dark_color : m.light_color;
          dotsHtml += '<button type="button" class="pill' + (state.filterMemberId === m.id ? ' is-active' : '') + '" data-member="' + esc(m.id) + '"><span class="dot" style="background:' + col + '"></span><span>' + esc(m.display_name) + '</span></button>';
        });
        document.getElementById('dots').innerHTML = dotsHtml;

        var weeks = [];
        for (var w = 0; w < Math.floor(hm.length / 7); w++) weeks.push(hm.slice(w * 7, w * 7 + 7));
        var hmHtml = '<div class="hm-weeks">';
        weeks.forEach(function (wk) {
          hmHtml += '<div class="hm-col">';
          wk.forEach(function (day) {
            var ids = day.entries.filter(function (e) { return !state.filterMemberId || e.member_id === state.filterMemberId; }).map(function (e) { return e.member_id; });
            var bg = buildBg(ids, mMap);
            var dim = state.filterMemberId && day.entries.length > 0 && ids.length === 0;
            var sel = day.date === state.selectedDate;
            hmHtml += '<button type="button" class="cell' + (sel ? ' is-selected' : '') + (dim ? ' is-dimmed' : '') + '" data-date="' + esc(day.date) + '" style="background:' + bg + '"></button>';
          });
          hmHtml += '</div>';
        });
        hmHtml += '</div>';
        document.getElementById('hm').innerHTML = hmHtml;

        var selDay = hm.find(function (x) { return x.date === state.selectedDate; });
        var dl = document.getElementById('day-line');
        if (selDay && selDay.entries.length) {
          dl.innerHTML = '<strong class="mono">' + esc(selDay.date.slice(5)) + '</strong> ' + esc(selDay.entries.map(function (e) {
            var m = mMap[e.member_id];
            return (m ? m.display_name : e.member_id) + '·' + e.summary;
          }).join(' / '));
        } else {
          dl.innerHTML = '<strong class="mono">' + esc((state.selectedDate || '').slice(5)) + '</strong> —';
        }

        var openB = (d.bounties || []).filter(function (b) { return b.status === 'open'; }).slice(0, 3);
        document.getElementById('bounties').innerHTML = openB.length ? openB.map(function (b) {
          var am = mMap[b.author_id];
          var col = am ? (state.theme === 'dark' ? am.dark_color : am.light_color) : '#888';
          return '<div class="b-row"><span class="b-id mono">' + esc(b.id) + '</span><span class="dot" style="background:' + col + '"></span><span class="b-title">' + esc(b.title) + '</span><button type="button" class="act-btn" data-bounty="' + esc(b.id) + '">接榜</button></div>';
        }).join('') : '<div style="font-size:12px;color:var(--p-muted)">暂无待解悬赏</div>';

        var bk = (d.books || [])[0];
        var bookBtn = document.getElementById('book-btn');
        if (bk) {
          document.getElementById('book-text').textContent = bk.title + ' · ' + bk.done_chapters + '/' + bk.total_chapters;
          if (bk.next_chapter) {
            bookBtn.hidden = false;
            bookBtn.setAttribute('data-book', bk.id);
            bookBtn.setAttribute('data-ch', String(bk.next_chapter.num));
            bookBtn.textContent = '精读 Ch.' + bk.next_chapter.num;
          } else {
            bookBtn.hidden = true;
          }
        }
        var rec = d.latest_receipt;
        var revBtn = document.getElementById('revert-btn');
        if (rec) {
          document.getElementById('receipt-text').textContent = (rec.reverted ? '已回滚 ' : '') + rec.commit_hash + ' · ' + rec.text;
          revBtn.hidden = Boolean(rec.reverted);
          revBtn.setAttribute('data-hash', rec.commit_hash);
        }
      }

      window.addEventListener('message', function (ev) {
        var msg = ev.data;
        if (!msg || typeof msg !== 'object') return;
        if (initReqId !== null && msg.id === initReqId && msg.result && !hostInitialized) {
          hostInitialized = true;
          if (msg.result.hostContext && msg.result.hostContext.theme) {
            state.theme = msg.result.hostContext.theme === 'dark' ? 'dark' : 'light';
          }
          sendNotify('ui/notifications/initialized', {});
          render();
          setTimeout(function () {
            if (!state.data) {
              sendHost('tools/call', { name: 'dashboard', arguments: {} });
            }
          }, 250);
        }
        if (msg.result && msg.result.structuredContent) {
          state.data = msg.result.structuredContent;
          render();
        }
        if (msg.method === 'ui/notifications/host-context-changed' && msg.params && msg.params.theme) {
          state.theme = msg.params.theme === 'dark' ? 'dark' : 'light';
          render();
        }
        if (msg.method === 'ui/notifications/tool-result' && msg.params && msg.params.structuredContent) {
          state.data = msg.params.structuredContent;
          render();
        }
      });

      document.addEventListener('click', function (ev) {
        var t = ev.target;
        if (!t || !t.closest) return;
        var m = t.closest('[data-member]');
        if (m) {
          var id = m.getAttribute('data-member');
          state.filterMemberId = (id === 'all' || state.filterMemberId === id) ? null : id;
          render();
          return;
        }
        var c = t.closest('[data-date]');
        if (c) { state.selectedDate = c.getAttribute('data-date'); render(); return; }
        var b = t.closest('[data-bounty]');
        if (b) {
          sendHost('ui/message', { role: 'user', content: [{ type: 'text', text: '请帮我调取悬赏 ' + b.getAttribute('data-bounty') + ' 的关联资料，我想接榜解答。' }] });
          return;
        }
        var bk = t.closest('#book-btn');
        if (bk && !bk.hidden) {
          sendHost('ui/message', { role: 'user', content: [{ type: 'text', text: '请精读入库图书馆书籍 `' + bk.getAttribute('data-book') + '` 的第 ' + bk.getAttribute('data-ch') + ' 章。' }] });
          return;
        }
        var rv = t.closest('#revert-btn');
        if (rv && !rv.hidden) {
          sendHost('ui/message', { role: 'user', content: [{ type: 'text', text: '请回滚提交 `' + rv.getAttribute('data-hash') + '`。' }] });
        }
      });

      initReqId = sendHost('ui/initialize', {
        appInfo: { name: 'CoLib', version: '0.2.0' },
        appCapabilities: {},
        protocolVersion: '2025-03-26'
      });
    })();
  </script>
</body>
</html>
"#
}

/// Self-contained sanitized Shopify Polaris showcase page for GitHub Pages (`colib build-pages`).
pub fn render_github_pages_html(dashboard_json: &str) -> String {
    let safe_json = dashboard_json.replace("</", "<\\/");
    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN" data-theme="light">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>CoLib</title>
  <style>
    :root, [data-theme="light"] {{
      color-scheme: light;
      --p-bg: #f1f1f1;
      --p-surface: #ffffff;
      --p-surface-2: #f7f7f7;
      --p-fill-2: #e3e3e3;
      --p-text: #303030;
      --p-muted: #616161;
      --p-border: #e3e3e3;
      --p-primary: #303030;
      --p-primary-fg: #ffffff;
      --p-success: #0c5132;
      --p-done: #5c33a2;
      --heatmap-empty: #e8e8e8;
      --p-shadow: 0 1px 0 rgba(26,26,26,0.07), 0 1px 3px rgba(0,0,0,0.05), inset 0 0 0 1px rgba(0,0,0,0.06);
    }}
    [data-theme="dark"] {{
      color-scheme: dark;
      --p-bg: #111213;
      --p-surface: #1c1e21;
      --p-surface-2: #26292d;
      --p-fill-2: #2f3338;
      --p-text: #e3e5e8;
      --p-muted: #9ca3af;
      --p-border: #30343a;
      --p-primary: #e3e5e8;
      --p-primary-fg: #111213;
      --p-success: #4ade80;
      --p-done: #c084fc;
      --heatmap-empty: #2a2e33;
      --p-shadow: 0 1px 2px rgba(0,0,0,0.35), inset 0 0 0 1px rgba(255,255,255,0.08);
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      background: var(--p-bg);
      color: var(--p-text);
      font-family: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans SC", sans-serif;
      font-size: 14px;
      line-height: 1.48;
      -webkit-font-smoothing: antialiased;
    }}
    .mono {{ font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }}
    button {{ font: inherit; color: inherit; cursor: pointer; }}
    .topbar {{ background: var(--p-surface); box-shadow: 0 1px 0 var(--p-border); }}
    .topbar-inner {{
      max-width: 920px;
      margin: 0 auto;
      padding: 12px 20px;
      display: flex;
      justify-content: space-between;
      align-items: center;
    }}
    .brand {{ font-size: 15px; font-weight: 700; }}
    .btn {{
      padding: 6px 12px;
      border-radius: 8px;
      border: 0;
      background: var(--p-surface-2);
      box-shadow: inset 0 0 0 1px var(--p-border);
      font-size: 12px;
      font-weight: 500;
    }}
    .wrap {{ max-width: 920px; margin: 0 auto; padding: 28px 20px 52px; }}
    .hero-row {{ display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 14px; }}
    .hero-title {{ margin: 0; font-size: 24px; font-weight: 700; letter-spacing: -0.02em; }}
    .streak {{
      font-size: 12px;
      font-weight: 600;
      padding: 4px 12px;
      border-radius: 999px;
      background: var(--p-surface);
      box-shadow: var(--p-shadow);
    }}
    .pills {{ display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 16px; }}
    .pill {{
      display: inline-flex;
      align-items: center;
      gap: 7px;
      padding: 5px 12px;
      border-radius: 999px;
      border: 0;
      background: var(--p-surface);
      box-shadow: var(--p-shadow);
      font-size: 12px;
      font-weight: 500;
    }}
    .pill.is-active {{ background: var(--p-primary); color: var(--p-primary-fg); font-weight: 600; }}
    .dot {{ width: 9px; height: 9px; border-radius: 50%; display: inline-block; flex-shrink: 0; }}
    .card {{
      border-radius: 12px;
      background: var(--p-surface);
      box-shadow: var(--p-shadow);
      margin-bottom: 20px;
      overflow: hidden;
    }}
    .card-pad {{ padding: 20px; }}
    .card-head {{ padding: 12px 16px; border-bottom: 1px solid var(--p-border); font-size: 13px; font-weight: 600; }}
    .hm-scroll {{ overflow-x: auto; }}
    .hm-weeks {{ display: flex; gap: 6px; }}
    .hm-col {{ display: grid; grid-template-rows: repeat(7, 22px); gap: 6px; }}
    .cell {{ width: 22px; height: 22px; padding: 0; border: 0; border-radius: 5px; }}
    .cell.is-selected {{ outline: 2px solid var(--p-text); outline-offset: 2px; }}
    .cell.is-dimmed {{ opacity: 0.2; }}
    .day-bar {{
      margin-top: 14px;
      padding: 10px 12px;
      border-radius: 8px;
      background: var(--p-surface-2);
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 10px;
    }}
    .day-chip {{
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 3px 10px;
      border-radius: 999px;
      background: var(--p-surface);
      box-shadow: 0 1px 2px rgba(0,0,0,0.06);
      font-size: 12px;
    }}
    .two-col {{ display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 16px; }}
    .list {{ list-style: none; margin: 0; padding: 0; }}
    .row {{
      padding: 11px 16px;
      border-top: 1px solid var(--p-border);
      display: flex;
      align-items: center;
      gap: 8px;
    }}
    .row:first-child {{ border-top: 0; }}
    .tag {{ font-size: 11px; font-weight: 600; padding: 2px 7px; border-radius: 6px; background: var(--p-surface-2); flex-shrink: 0; }}
    .row-title {{ font-size: 13px; flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }}
    .status-open {{ color: var(--p-success); font-size: 12px; font-weight: 600; }}
    .status-done {{ color: var(--p-done); font-size: 12px; font-weight: 600; }}
    .book {{ padding: 12px 16px; border-top: 1px solid var(--p-border); display: grid; gap: 7px; }}
    .book:first-child {{ border-top: 0; }}
    .book-top {{ display: flex; justify-content: space-between; gap: 8px; }}
    .track {{ height: 6px; border-radius: 999px; background: var(--p-fill-2); overflow: hidden; }}
    .fill {{ height: 100%; background: var(--p-primary); border-radius: 999px; }}
    .readers {{ display: flex; gap: 5px; }}
    @media (max-width: 780px) {{ .two-col {{ grid-template-columns: 1fr; }} }}
  </style>
</head>
<body>
  <header class="topbar">
    <div class="topbar-inner">
      <span class="brand">CoLib</span>
      <button type="button" id="theme-btn" class="btn">深色</button>
    </div>
  </header>
  <main class="wrap">
    <div class="hero-row">
      <h1 id="headline" class="hero-title">今日 0 人在学</h1>
      <span id="streak" class="streak mono">连学 0 天</span>
    </div>
    <div id="pills" class="pills"></div>
    <div class="card card-pad">
      <div class="hm-scroll"><div id="hm"></div></div>
      <div id="day-bar" class="day-bar"></div>
    </div>
    <div class="two-col">
      <section class="card">
        <div class="card-head">悬赏</div>
        <ul id="bounties" class="list"></ul>
      </section>
      <section class="card">
        <div class="card-head">图书馆</div>
        <ul id="books" class="list"></ul>
      </section>
    </div>
  </main>
  <script id="colib-data" type="application/json">{safe_json}</script>
  <script>
    (function () {{
      var data = JSON.parse(document.getElementById('colib-data').textContent || '{{}}');
      var state = {{ theme: 'light', filterMemberId: null, selectedDate: data.today || '' }};
      function esc(s) {{ return String(s == null ? '' : s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;'); }}
      function buildBg(ids, mMap) {{
        if (!ids || !ids.length) return 'var(--heatmap-empty)';
        var cols = [];
        ids.forEach(function (id) {{
          var m = mMap[id]; if (!m) return;
          var c = state.theme === 'dark' ? m.dark_color : m.light_color;
          if (cols.indexOf(c) === -1) cols.push(c);
        }});
        if (!cols.length) return 'var(--heatmap-empty)';
        if (cols.length === 1) return cols[0];
        var stops = [];
        for (var i = 0; i < cols.length; i++) stops.push(cols[i] + ' ' + ((i / cols.length) * 100).toFixed(2) + '% ' + (((i + 1) / cols.length) * 100).toFixed(2) + '%');
        return 'linear-gradient(135deg, ' + stops.join(', ') + ')';
      }}
      function render() {{
        document.documentElement.setAttribute('data-theme', state.theme);
        document.getElementById('theme-btn').textContent = state.theme === 'dark' ? '浅色' : '深色';
        var mMap = {{}}; (data.members || []).forEach(function (m) {{ mMap[m.id] = m; }});
        var hm = data.heatmap || [];
        var todayDay = hm.length ? hm[hm.length - 1] : null;
        var seenToday = {{}};
        (todayDay ? todayDay.entries : []).forEach(function (e) {{ if (e && e.member_id) seenToday[e.member_id] = true; }});
        document.getElementById('headline').textContent = '今日 ' + Object.keys(seenToday).length + ' 人在学';
        document.getElementById('streak').textContent = '连学 ' + (data.streak || 0) + ' 天';
        var pHtml = '<button type="button" class="pill' + (state.filterMemberId === null ? ' is-active' : '') + '" data-member="all">全部 ' + (data.members || []).length + ' 人</button>';
        (data.members || []).forEach(function (m) {{
          var col = state.theme === 'dark' ? m.dark_color : m.light_color;
          pHtml += '<button type="button" class="pill' + (state.filterMemberId === m.id ? ' is-active' : '') + '" data-member="' + esc(m.id) + '"><span class="dot" style="background:' + col + '"></span><span>' + esc(m.display_name) + '</span></button>';
        }});
        document.getElementById('pills').innerHTML = pHtml;
        var weeks = []; for (var w = 0; w < Math.floor(hm.length / 7); w++) weeks.push(hm.slice(w * 7, w * 7 + 7));
        var hHtml = '<div class="hm-weeks">';
        weeks.forEach(function (wk) {{
          hHtml += '<div class="hm-col">';
          wk.forEach(function (day) {{
            var ids = day.entries.filter(function (e) {{ return !state.filterMemberId || e.member_id === state.filterMemberId; }}).map(function (e) {{ return e.member_id; }});
            var bg = buildBg(ids, mMap);
            var dim = state.filterMemberId && day.entries.length && !ids.length;
            var sel = day.date === state.selectedDate;
            hHtml += '<button type="button" class="cell' + (sel ? ' is-selected' : '') + (dim ? ' is-dimmed' : '') + '" data-date="' + esc(day.date) + '" style="background:' + bg + '"></button>';
          }});
          hHtml += '</div>';
        }});
        hHtml += '</div>';
        document.getElementById('hm').innerHTML = hHtml;
        var selDay = hm.find(function (d) {{ return d.date === state.selectedDate; }});
        document.getElementById('day-bar').innerHTML = (!selDay || !selDay.entries.length)
          ? '<span class="mono" style="font-size:12px;font-weight:600">' + esc(state.selectedDate) + '</span><span>—</span>'
          : '<span class="mono" style="font-size:12px;font-weight:600">' + esc(selDay.date) + '</span>' + selDay.entries.map(function (e) {{
              var m = mMap[e.member_id];
              var col = m ? (state.theme === 'dark' ? m.dark_color : m.light_color) : '#888';
              return '<span class="day-chip"><span class="dot" style="background:' + col + '"></span><strong>' + esc(m ? m.display_name : e.member_id) + '</strong><span>' + esc(e.summary) + '</span></span>';
            }}).join('');
        document.getElementById('bounties').innerHTML = (data.bounties || []).map(function (b) {{
          var am = mMap[b.author_id]; var sm = b.solved_by ? mMap[b.solved_by] : null;
          var col = am ? (state.theme === 'dark' ? am.dark_color : am.light_color) : '#888';
          return '<li class="row"><span class="tag mono">' + esc(b.id) + '</span><span class="dot" style="background:' + col + '"></span><span class="row-title">' + esc(b.title) + '</span><span class="' + (b.status === 'solved' ? 'status-done' : 'status-open') + '">' + (b.status === 'solved' ? '✓ ' + esc(sm ? sm.display_name : b.solved_by) : '待解') + '</span></li>';
        }}).join('');
        document.getElementById('books').innerHTML = (data.books || []).map(function (bk) {{
          var pct = bk.total_chapters ? Math.round((bk.done_chapters / bk.total_chapters) * 100) : 0;
          return '<li class="book"><div class="book-top"><span class="row-title">' + esc(bk.title) + '</span><span class="mono" style="font-size:12px;color:var(--p-muted)">' + bk.done_chapters + '/' + bk.total_chapters + '</span></div><div class="track"><div class="fill" style="width:' + pct + '%"></div></div><div class="readers">' + (bk.readers || []).map(function (rid) {{
            var rm = mMap[rid]; if (!rm) return '';
            var col = state.theme === 'dark' ? rm.dark_color : rm.light_color;
            return '<span class="dot" title="' + esc(rm.display_name) + '" style="background:' + col + '"></span>';
          }}).join('') + '</div></li>';
        }}).join('');
      }}
      document.addEventListener('click', function (ev) {{
        var t = ev.target; if (!t || !t.closest) return;
        if (t.closest('#theme-btn')) {{ state.theme = state.theme === 'dark' ? 'light' : 'dark'; render(); return; }}
        var m = t.closest('[data-member]'); if (m) {{ var id = m.getAttribute('data-member'); state.filterMemberId = (id === 'all' || state.filterMemberId === id) ? null : id; render(); return; }}
        var c = t.closest('[data-date]'); if (c) {{ state.selectedDate = c.getAttribute('data-date'); render(); }}
      }});
      render();
    }})();
  </script>
</body>
</html>
"#
    )
}
