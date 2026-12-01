import { translate, type Locale } from "./catalog.ts";

/** Match only known, bounded application diagnostics. Never translate arbitrary
 * provider content as a template, change codes, or reinterpret its meaning. */
export function translateDiagnostic(message:string,locale:Locale):string {
  if(locale==="en")return message;
  const t=(key:string,values:Record<string,string|number>={})=>translate(locale,key,values);
  let m:RegExpMatchArray|null;
  if((m=message.match(/^No (Claude Code|Codex|Antigravity) session logs found\.$/)))return t("No {source} session logs found.",{source:m[1]!});
  if((m=message.match(/^(Claude Code|Codex|Antigravity): (\d+) older session file\(s\) are still being read in the background; totals are complete only for activity after (\d{4}-\d{2}-\d{2}|an earlier pass)\.$/)))return t("{source}: older session files still being read: {count}. Totals are complete only for activity after {date}.",{source:m[1]!,count:m[2]!,date:m[3]==="an earlier pass"?t("an earlier pass"):m[3]!});
  if((m=message.match(/^(Claude Code|Codex|Antigravity) scan stopped at its time or record budget; totals are partial\.$/)))return t("{source} scan stopped at its time or record budget; totals are partial.",{source:m[1]!});
  if((m=message.match(/^(\d+) session file\(s\) could not be read\.$/)))return t("Session files that could not be read: {count}.",{count:m[1]!});
  if((m=message.match(/^(\d+) very large (Claude Code|Codex|Antigravity) record\(s\) were skipped; totals may be slightly low\.$/)))return t("Very large {source} records skipped: {count}; totals may be slightly low.",{count:m[1]!,source:m[2]!});
  if((m=message.match(/^(Claude Code|Codex|Antigravity) history scanning is turned off\. QuotaOps did not read these files\.$/)))return t("{source} history scanning is turned off. QuotaOps did not read these files.",{source:m[1]!});
  if(message==="The usage ledger reached its size limit; newer records are not stored."||message==="Not checked yet in this session.")return t(message);
  return t("Additional technical details may be in English.")+" "+message;
}
