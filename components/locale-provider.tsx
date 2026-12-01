"use client";
import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { LOCALES, LOCALE_KEY, parseLocale, localeDirection, translate, type Locale, type Translation } from "@/lib/i18n/catalog";
import { getDesktopBridge } from "@/lib/collector-transport";

const LocaleContext = createContext<{locale:Locale;setLocale:(locale:Locale)=>void;t:Translation;ready:boolean;busy:boolean;failed:boolean}>({
  locale:"en",setLocale:()=>undefined,t:(key,values)=>translate("en",key,values),ready:false,busy:false,failed:false,
});
function readReply(reply:unknown):Locale|null{
  if(!reply || typeof reply!=="object" || !("locale" in reply))return null;
  return LOCALES.find(item=>item.id===reply.locale)?.id ?? null;
}
export function LocaleProvider({children}:{children:ReactNode}) {
  const [locale,setLocaleState] = useState<Locale>("en");
  const [ready,setReady]=useState(false);
  const [busy,setBusy]=useState(false);
  const [failed,setFailed]=useState(false);
  const pending=useRef(false);
  useEffect(()=>{
    let active=true;
    const init=async()=>{
      const bridge=getDesktopBridge();
      if(bridge?.getLocale && bridge.setLocale){
        try {
          const selected=readReply(await bridge.getLocale());
          if(active && selected)setLocaleState(selected);
          else if(active)setFailed(true);
        } catch { if(active)setFailed(true); }
      } else {
        try { if(active)setLocaleState(parseLocale(localStorage.getItem(LOCALE_KEY))); } catch { /* default English */ }
      }
      if(active)setReady(true);
    };
    void init();
    return ()=>{active=false;};
  },[]);
  useEffect(()=>{
    document.documentElement.lang=locale;
    document.documentElement.dir=localeDirection(locale);
  },[locale]);
  const value=useMemo(()=>({
    locale,ready,busy,failed,
    setLocale:(next:Locale)=>{
      if(!ready||pending.current)return;
      const valid=parseLocale(next);
      setFailed(false);
      const bridge=getDesktopBridge();
      if(bridge?.getLocale && bridge.setLocale){
        pending.current=true;
        setBusy(true);
        void bridge.setLocale(valid).then(reply=>{
          const selected=readReply(reply);
          if(selected===valid)setLocaleState(selected);
          else setFailed(true);
        }).catch(()=>setFailed(true)).finally(()=>{pending.current=false;setBusy(false);});
      }else{
        setLocaleState(valid);
        try { localStorage.setItem(LOCALE_KEY,valid); } catch { /* in-memory preference */ }
      }
    },
    t:(key:string,values?:Record<string,string|number>)=>translate(locale,key,values),
  }),[locale,ready,busy,failed]);
  return <LocaleContext.Provider value={value}>{children}</LocaleContext.Provider>;
}
export function useLocale(){return useContext(LocaleContext);}
export function LanguageSettings(){
  const {locale,setLocale,t,ready,busy,failed}=useLocale();
  return <section className="workspace-summary-card" aria-label={t("Language")}>
    <h2>{t("Language")}</h2>
    <p>{t("Choose your display language. Technical provider messages may remain in their original language.")}</p>
    <select className="locale-select" data-testid="display-language" aria-label={t("Language")} value={locale} disabled={!ready||busy} onChange={event=>setLocale(parseLocale(event.target.value))}>
      {LOCALES.map(item=><option key={item.id} value={item.id} lang={item.id} dir={localeDirection(item.id)}>{item.name}</option>)}
    </select>
    {failed?<p role="alert">{t("Could not save the language preference.")}</p>:null}
  </section>;
}
