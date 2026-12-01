"use client";
import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { LOCALES, LOCALE_KEY, parseLocale, localeDirection, translate, type Locale, type Translation } from "@/lib/i18n/catalog";

const LocaleContext = createContext<{locale:Locale;setLocale:(locale:Locale)=>void;t:Translation}>({
  locale:"en",setLocale:()=>undefined,t:(key,values)=>translate("en",key,values),
});
export function LocaleProvider({children}:{children:ReactNode}) {
  const [locale,setLocaleState] = useState<Locale>("en");
  useEffect(()=>{
    try { setLocaleState(parseLocale(localStorage.getItem(LOCALE_KEY))); } catch { /* default English */ }
  },[]);
  useEffect(()=>{
    document.documentElement.lang=locale;
    document.documentElement.dir=localeDirection(locale);
  },[locale]);
  const value=useMemo(()=>({
    locale,
    setLocale:(next:Locale)=>{
      const valid=parseLocale(next);
      setLocaleState(valid);
      try { localStorage.setItem(LOCALE_KEY,valid); } catch { /* in-memory preference */ }
    },
    t:(key:string,values?:Record<string,string|number>)=>translate(locale,key,values),
  }),[locale]);
  return <LocaleContext.Provider value={value}>{children}</LocaleContext.Provider>;
}
export function useLocale(){return useContext(LocaleContext);}
export function LanguageSettings(){
  const {locale,setLocale,t}=useLocale();
  return <section className="workspace-summary-card" aria-label={t("Language")}>
    <h2>{t("Language")}</h2>
    <p>{t("Choose your display language. Some screens still use English in this preview.")}</p>
    <select className="locale-select" data-testid="display-language" aria-label={t("Language")} value={locale} onChange={event=>setLocale(parseLocale(event.target.value))}>
      {LOCALES.map(item=><option key={item.id} value={item.id} lang={item.id} dir={localeDirection(item.id)}>{item.name}</option>)}
    </select>
  </section>;
}
