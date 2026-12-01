import { formatCountdown } from "../quota.ts";
import { translate, type Locale } from "./catalog.ts";

export function localizedNumber(value:number,locale:Locale):string {
  return new Intl.NumberFormat(locale==="en"?undefined:locale).format(value);
}
export function localizedCountdown(resetAt:string|null,nowMs:number,locale:Locale):string {
  if(locale==="en")return formatCountdown(resetAt,nowMs);
  const target=resetAt===null?NaN:Date.parse(resetAt);
  if(!Number.isFinite(target))return translate(locale,"Unknown reset");
  if(target<=nowMs)return translate(locale,"Reset reached");
  const total=Math.ceil((target-nowMs)/60000);
  const days=Math.floor(total/1440),hours=Math.floor((total%1440)/60),minutes=total%60;
  const unit=(value:number,name:string)=>new Intl.NumberFormat(locale,{style:"unit",unit:name,unitDisplay:"short"}).format(value);
  return [days?unit(days,"day"):"",days||hours?unit(hours,"hour"):"",unit(minutes,"minute")].filter(Boolean).join(" ");
}
