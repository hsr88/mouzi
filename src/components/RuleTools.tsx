import { useState } from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { defaultRuleOptions, Rule, RuleOptions } from "../store/useAppStore";
import { normalizeExtensions } from "../utils/ruleInput";
import { fieldClass, buttonClass, errorText } from "./BetaControls";

type Editor = { rule: Rule; onChange: (rule: Rule) => void };

export function duplicateRule(rule: Rule, rules: Rule[], baseName: string): Rule {
  let name = baseName;
  let index = 2;
  while (rules.some(item => item.name === name)) name = baseName + " " + index++;
  return { ...structuredClone(rule), id: undefined, name, enabled: false };
}

export function AgeCondition({ rule, onChange }: Editor) {
  const { t } = useTranslation();
  const options = { ...defaultRuleOptions, ...rule.options };
  const age = options.age;
  const change = (value: RuleOptions["age"]) => onChange({ ...rule, options: { ...options, age: value } });
  return <div className="flex flex-wrap items-end gap-3 text-sm">
    <label className="min-w-0 flex-1 basis-44">{t("tools.age")}
      <select className={fieldClass} value={age?.comparison ?? ""} onChange={event => {
        const value = event.target.value;
        change(value ? { comparison: value === "newer" ? "newer" : "older", amount: age?.amount ?? 30, unit: age?.unit ?? "days" } : null);
      }}>
        <option value="">{t("tools.any")}</option>
        <option value="older">{t("tools.older")}</option>
        <option value="newer">{t("tools.newer")}</option>
      </select>
    </label>
    {age && <>
      <label className="min-w-0 basis-24">{t("tools.amount")}
        <input required type="number" min={1} max={9999} step={1} className={fieldClass}
          value={age.amount || ""} onChange={e => change({ ...age, amount: Number(e.target.value) })} />
      </label>
      <label className="min-w-0 flex-1 basis-28">{t("tools.unit")}
        <select className={fieldClass} value={age.unit}
          onChange={e => change({ ...age, unit: e.target.value === "months" ? "months" : "days" })}>
          <option value="days">{t("tools.days")}</option>
          <option value="months">{t("tools.months")}</option>
        </select>
      </label>
    </>}
  </div>;
}

export function MoveOptions({ rule, onChange }: Editor) {
  const { t } = useTranslation();
  const options = { ...defaultRuleOptions, ...rule.options };
  const cleanup = options.cleanup;
  const change = (updates: Partial<RuleOptions>) => onChange({ ...rule, options: { ...options, ...updates } });
  return <div className="space-y-3 text-sm">
    <label className="block">{t("tools.date")}
      <select className={fieldClass} value={options.use_modified_date ? "modified" : "now"}
        onChange={e => change({ use_modified_date: e.target.value === "modified" })}>
        <option value="now">{t("tools.now")}</option>
        <option value="modified">{t("tools.modified")}</option>
      </select>
    </label>
    <p className="text-xs break-words">{t("tools.example")} <code>Archive/{'{year}'}-Q{'{quarter}'}/{'{month}'}</code></p>
    <label className="flex items-center gap-2">
      <input type="checkbox" checked={!!cleanup} onChange={e => change({ cleanup: e.target.checked
        ? { case: "keep", separator: "space", remove: "" } : null })} />
      {t("tools.clean")}
    </label>
    {cleanup && <>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="min-w-0">{t("tools.case")}
          <select className={fieldClass} value={cleanup.case} onChange={e => change({ cleanup: { ...cleanup, case: e.target.value as typeof cleanup.case } })}>
            {(["keep", "lower", "upper"] as const).map(key => <option key={key} value={key}>{t("tools." + key)}</option>)}
          </select>
        </label>
        <label className="min-w-0">{t("tools.spaces")}
          <select className={fieldClass} value={cleanup.separator} onChange={e => change({ cleanup: { ...cleanup, separator: e.target.value as typeof cleanup.separator } })}>
            <option value="space">{t("tools.space")}</option>
            <option value="hyphen">-</option>
            <option value="underscore">_</option>
          </select>
        </label>
        <label className="sm:col-span-2">{t("tools.remove")}
          <input className={fieldClass} maxLength={128} placeholder="!#()" value={cleanup.remove}
            onChange={e => change({ cleanup: { ...cleanup, remove: e.target.value } })} />
        </label>
      </div>
    </>}
  </div>;
}

type Result = { status: "matched" | "nomatch" | "ignored" | "trash" | "skipped"; destination?: string };
export function RuleTest({ rule }: { rule: Rule }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<{ draft: Rule; message: string; error?: boolean }>();
  async function test() {
    setBusy(true);
    try {
      const path = await open({ directory: false, multiple: false });
      if (!path) return;
      const result = await invoke<Result>("test_rule_cmd", {
        rule: { ...rule, extensions: normalizeExtensions(rule.extensions) }, path,
      });
      setAnswer({ draft: rule, message: [path, t("tools." + result.status), result.destination].filter(Boolean).join("\n") });
    } catch (error) {
      setAnswer({ draft: rule, message: errorText(error), error: true });
    } finally { setBusy(false); }
  }
  return <div className="space-y-2 border-t border-border pt-3">
    <div className="flex items-center flex-wrap gap-3">
      <button type="button" className={buttonClass} onClick={test} disabled={busy}>
        {t(busy ? "tools.testing" : "tools.test")}
      </button>
      <p className="flex-1 basis-48 text-xs">{t("tools.hint")}</p>
    </div>
    {!busy && answer?.draft === rule && <p role={answer.error ? "alert" : "status"}
      className="whitespace-pre-line break-all rounded-md bg-surface px-3 py-2 text-sm">{answer.message}</p>}
  </div>;
}
