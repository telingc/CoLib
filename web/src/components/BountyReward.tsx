import { CakeSlice, Coffee, CupSoda, Gift, Utensils } from "lucide-react";
import type { Reward, RewardScope } from "@/lib/types";
import { cn } from "@/lib/utils";

const rewards = {
  coffee: { label: "咖啡", icon: Coffee },
  milk_tea: { label: "奶茶", icon: CupSoda },
  dessert: { label: "甜点", icon: CakeSlice },
  meal: { label: "请吃饭", icon: Utensils },
  custom: { label: "作者自定", icon: Gift },
};

export const scopeName: Record<RewardScope, string> = {
  first: "首位获采纳者",
  first_two: "前两名获采纳者",
  accepted: "所有获采纳者",
  all_submitters: "所有提交者",
};

export function rewardName(reward?: Reward | null) {
  return reward && Object.hasOwn(rewards, reward) ? rewards[reward].label : "无奖励";
}

export function BountyReward({
  reward,
  className,
}: {
  reward?: Reward | null;
  className?: string;
}) {
  if (!reward || !Object.hasOwn(rewards, reward)) return null;
  const { label, icon: Icon } = rewards[reward];
  return (
    <span className={cn("inline-flex shrink-0 items-center gap-1 font-medium", className)}>
      <Icon className="size-3.5" aria-hidden="true" />
      {label}
    </span>
  );
}

export function RewardPicker({
  value,
  onChange,
  scope,
  onScope,
  disabled,
}: {
  value?: Reward;
  onChange: (reward?: Reward) => void;
  scope: RewardScope;
  onScope: (scope: RewardScope) => void;
  disabled: boolean;
}) {
  const choices: (Reward | undefined)[] = [
    undefined,
    "coffee",
    "milk_tea",
    "dessert",
    "meal",
    "custom",
  ];
  return (
    <fieldset className="min-w-0" disabled={disabled}>
      <legend className="mb-1.5 text-[11px] text-muted-foreground">
        悬赏奖励{value && " · 线下兑现"}
      </legend>
      <div className="flex flex-wrap gap-1">
        {choices.map((code) => (
          <button
            key={code ?? "none"}
            type="button"
            aria-pressed={code === value}
            className={cn(
              "inline-flex min-h-7 items-center rounded-lg border px-2 text-[11px] transition-colors",
              code === value
                ? "border-primary bg-primary text-primary-foreground"
                : "border-transparent bg-muted/60 text-muted-foreground hover:text-foreground",
            )}
            onClick={() => onChange(code)}
          >
            {code ? <BountyReward reward={code} /> : "无奖励"}
          </button>
        ))}
      </div>
      {value && (
        <div className="mt-2.5 space-y-1.5">
          <div role="group" aria-label="奖励范围" className="flex flex-wrap items-center gap-1">
            {(Object.keys(scopeName) as RewardScope[]).map((key) => (
              <button
                type="button"
                key={key}
                aria-pressed={scope === key}
                onClick={() => onScope(key)}
                className={cn(
                  "min-h-7 rounded-lg border px-2 text-[11px] transition-colors",
                  scope === key
                    ? "border-foreground/40 bg-accent font-medium text-foreground"
                    : "border-transparent text-muted-foreground hover:bg-muted",
                )}
              >
                {scopeName[key]}
              </button>
            ))}
          </div>
          {value === "custom" && (
            <p className="text-[11px] text-muted-foreground">在题面中说明奖励和兑现方式即可。</p>
          )}
        </div>
      )}
    </fieldset>
  );
}
