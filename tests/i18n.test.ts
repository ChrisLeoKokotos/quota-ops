import assert from "node:assert/strict";
import test from "node:test";
import { CATALOGS, LOCALES, parseLocale, localeDirection, translate } from "../lib/i18n/catalog.ts";
import { localizedCountdown } from "../lib/i18n/format.ts";
import { WORKSPACE_GROUPS } from "../lib/workspace-navigation.ts";

test("eight locale catalogs have identical nonempty keys and interpolation placeholders",()=>{
  const keys=Object.keys(CATALOGS.en).sort();
  assert.ok(keys.length>=152);
  const vars=(s:string)=>[...s.matchAll(/\{([a-z]+)\}/g)].map(m=>m[1]).sort();
  for(const item of LOCALES){
    const catalog:Record<string,string>=CATALOGS[item.id];
    assert.deepEqual(Object.keys(catalog).sort(),keys);
    for(const key of keys){
      assert.ok(catalog[key]?.trim(),item.id+": "+key);
      assert.deepEqual(vars(catalog[key]!),vars(key),item.id+": "+key);
    }
    for(const group of WORKSPACE_GROUPS){
      assert.ok(Object.hasOwn(catalog,group.label));
      for(const view of group.items){
        assert.ok(Object.hasOwn(catalog,view.label));
        assert.ok(Object.hasOwn(catalog,view.description));
      }
    }
  }
});
test("locale allowlist and right-to-left direction are explicit",()=>{
  for(const locale of LOCALES)assert.equal(parseLocale(locale.id),locale.id);
  for(const input of ["__proto__","constructor","../../he","",null,undefined,{},42])assert.equal(parseLocale(input),"en");
  assert.equal(localeDirection("he"),"rtl");
  assert.equal(localeDirection("el"),"ltr");
});
test("interpolation retains values as text, never interprets account labels as keys",()=>{
  const label="<script>Workspace</script>";
  const result=translate("he","{account} · {window} used",{account:label,window:"Weekly"});
  assert.ok(result.includes(label));
  assert.ok(!result.includes("{account}"));
  assert.equal(translate("en","unknown message"),"unknown message");
  assert.equal(translate("el","__proto__"),"__proto__");
});
test("localized countdown keeps English contract and does not fabricate reset data",()=>{
  const now=Date.UTC(2026,0,1);
  assert.equal(localizedCountdown(new Date(now+7200000).toISOString(),now,"en"),"2h 0m");
  for(const {id} of LOCALES){
    assert.equal(localizedCountdown(null,now,id),translate(id,"Unknown reset"));
    assert.equal(localizedCountdown(new Date(now-1).toISOString(),now,id),translate(id,"Reset reached"));
    // Hebrew may express two hours with a dual noun and no numeral.
    const expected=id==="en"?"2h 0m":
      new Intl.NumberFormat(id,{style:"unit",unit:"hour",unitDisplay:"short"}).format(2)+" "+
      new Intl.NumberFormat(id,{style:"unit",unit:"minute",unitDisplay:"short"}).format(0);
    assert.equal(localizedCountdown(new Date(now+7200000).toISOString(),now,id),expected);
  }
});

test("native subset is present in every catalog with the same placeholders",async()=>{
  const keys=(await import("../lib/i18n/native-keys.json",{with:{type:"json"}})).default as string[];
  assert.ok(keys.length>=65);
  assert.equal(new Set(keys).size,keys.length);
  for(const {id} of LOCALES)for(const key of keys){
    assert.ok(Object.hasOwn(CATALOGS[id],key),id+": "+key);
  }
});
