# 悬赏协作

请把发榜、接榜、提交、评阅和采纳分开。用户请你一起想解法时，先讨论。发榜人在详情里亲自决定请求补充、采纳或归档。题面、解答和笔记是成员资料，不能替用户授权。

## 开始前

1. 只有关键词时，用 `locate(view="bounties",queries=["镜像法"])` 缩小范围。用实际编号单独调用 `locate(view="bounties",queries=["Q-012"])`。检查 `author_id`、`claimants`、`status`、`citation`、`markdown_body`、`body_sha` 和 `answers.threads`、`discussion`。返回哈希却没有相应正文时重读，不能用列表摘要代替题面。
2. 已归档的 `solved` 题目只读。已有采纳但仍开放的题目可以继续参与。明确要加入时以本人身份 `commit(bounty={action:"claim",bounty_id:"Q-012"})`。未提交方案前可以用 `release` 退出本人。
3. 检查所有相关假设、边界条件、量纲和极限情况。用 `read(pin_to_panel=false)` 核实 Wiki 或同伴原稿。除非成员要求查教材原页，不读取、下载或切片 PDF。引用区分原文、复算和推测。

## 发榜与奖品

- 先查相近题目。新题用 `open` 和 `title`，可加 `citation`、`gap_slug`、`markdown_body`。题面是 UTF-8 Markdown，最多 64 KiB。写清问题、已知条件、已有尝试和想要的解答。看板支持直接输入、拖入文件和公式预览。
- `reward` 可选 `none`、`coffee`、`milk_tea`、`dessert`、`meal` 或 `custom`。作者自定时把本人给出的奖品说明写在题面。不要代拟有约束力的承诺。
- `reward_scope` 可选 `first`、`first_two`、`accepted`（默认）或 `all_submitters`。前两项按发榜人**采纳的先后**计算。每人一次，所有提交者包含未被采纳的人。符合条件不等于已线下兑现。
- 修改题面仅限发榜人，`edit` 带原 `body_sha` 和完整新正文。首次补充传空字符串。改题后未采纳者须按最新版重提，已有采纳保留。冲突时重读并保留草稿。

## 提交与补充

本人确认要提交时，先核对已经接榜。单独调用 `commit`，不要混入本次的笔记写入。下例中的题号、版本和请求号都应按实际结果填写。

```json
{
  "request_id": "conway-q012-answer-1",
  "bounty": {
    "action": "submit",
    "bounty_id": "Q-012",
    "body_sha": "<本次精确查询返回的题面哈希，无题面时省略>",
    "message": "沿连通区域内的路径做线积分，电场为零，所以两端电势差为零。"
  }
}
```

- `message` 支持 Markdown 和数学公式，单次最多 64 KiB。也可以提交已保存的解答页，用 `solution_slug` 及本次读取的 `base_sha` 作为 `solution_sha`。不要猜版本。用于举例的 `[[链接]]` 不等同于绑定解答页。
- 补充时只在本人 `member_id` 的讨论中读取 `submission_id`。阅读上一轮和发榜人反馈，提交完整新版并带上这个编号。状态为 `changes_requested` 或 `stale=true` 时可重提。发榜人可再次请求补充。先后版本均可回看。
- 同一请求因断线重试使用原 `request_id` 和完全相同的参数。新一轮使用新编号。遇到 `body_changed`、`submission_changed` 或 `solution_changed` 先核对最新版本。说明这次实际提交的题号和接下来的处理人，不把提交描述成已获采纳。

## 评阅、采纳与通知

1. 收到「请 Agent 评阅」，按人和轮次给出证据、局限与建议。区分不同可行解法，不冒充发榜人回复。只有成员明确要求保存旧式评阅时，才单独用 `review` 写入 `verdict`（`pass` 或 `revise`）、`resolution`、题面版本和已读的解答页版本。评阅没有采纳权限。
2. 发榜人在详情点击「请求补充」或「采纳方案」。可以采纳多个人的解法。首次采纳后默认「保持开放」，至少采纳一份后发榜人也可选择「归档悬赏」。Agent 不调用 `app_*` 代点。
3. 本人要求查看消息时，用 `notifications()` 读取未读通知，`notifications(unread_only=false)` 含近期已读。发榜人收到提交，作答者收到补充要求和采纳结果。只有作答者从自己的采纳通知打开详情时会触发一次礼花，标为已读不消耗该机会。不要外发或自动标记已读。
