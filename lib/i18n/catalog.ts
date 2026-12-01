import en from "./en.json" with { type: "json" };
import el from "./el.json" with { type: "json" };
import de from "./de.json" with { type: "json" };
import fr from "./fr.json" with { type: "json" };
import es from "./es.json" with { type: "json" };
import bg from "./bg.json" with { type: "json" };
import tr from "./tr.json" with { type: "json" };
import he from "./he.json" with { type: "json" };

export const LOCALES = [
  {id:"en",name:"English"},{id:"el",name:"Ελληνικά"},
  {id:"de",name:"Deutsch"},{id:"fr",name:"Français"},
  {id:"es",name:"Español"},{id:"bg",name:"Български"},
  {id:"tr",name:"Türkçe"},{id:"he",name:"עברית"},
] as const;
export type Locale = typeof LOCALES[number]["id"];
export const CATALOGS = {en,el,de,fr,es,bg,tr,he} satisfies Record<Locale,Record<keyof typeof en,string>>;
export const LOCALE_KEY = "quotaops:locale:v1";
export function parseLocale(value: unknown): Locale {
  return LOCALES.find(l=>l.id===value)?.id ?? "en";
}
export function localeDirection(locale: Locale): "rtl" | "ltr" {
  return locale==="he"?"rtl":"ltr";
}
export type Translation = (key: string, values?: Record<string,string|number>)=>string;
export function translate(locale: Locale,key: string,values: Record<string,string|number> = {}): string {
  const catalog: Record<string,string> = CATALOGS[locale];
  const template = Object.hasOwn(catalog,key) ? catalog[key]! : key;
  return template.replace(/\{([a-z]+)\}/g,(whole,name:string)=>Object.hasOwn(values,name)?String(values[name]):whole);
}
