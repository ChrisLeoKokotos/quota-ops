import assert from "node:assert/strict";
import test from "node:test";
import { createRequire } from "node:module";
import { mkdtemp, mkdir, writeFile, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CATALOGS, LOCALES } from "../lib/i18n/catalog.ts";
const require=createRequire(import.meta.url);
const {validLocale,createLocaleController}=require("../desktop/electron-ipc/locale.js") as {
  validLocale:(value:unknown)=>boolean;
  createLocaleController:(root:string,home:string)=>{locale:string;translate:(key:string,values?:Record<string,string|number>)=>string;setLocale:(value:unknown)=>boolean};
};
test("native locale is a strict allowlist, not a path or arbitrary IPC payload",()=>{
  for(const {id} of LOCALES)assert.equal(validLocale(id),true);
  for(const value of ["../he","en-US","__proto__","constructor",null,undefined,{},42,["en"],"EN"])assert.equal(validLocale(value),false);
});
test("native locale survives restart, rejects invalid input, and keeps consent copy intact",async()=>{
  const root=await mkdtemp(join(tmpdir(),"qo-native-locale-"));
  try{
    const catalogs=join(root,"catalogs"),home=join(root,"home");
    await mkdir(catalogs);
    for(const {id} of LOCALES)await writeFile(join(catalogs,id+".json"),JSON.stringify(CATALOGS[id]));
    for(const {id} of LOCALES){
      const separate=join(home,id);
      const c=createLocaleController(catalogs,separate);
      assert.equal(c.locale,"en");
      assert.equal(c.setLocale(id),true);
      assert.equal(c.translate("Quit"),CATALOGS[id].Quit);
      assert.equal(c.translate("Install QuotaOps {version}?",{version:"0.2.0"}).includes("0.2.0"),true);
      assert.equal(c.setLocale("../../he"),false);
      const restarted=createLocaleController(catalogs,separate);
      assert.equal(restarted.locale,id);
      assert.equal(restarted.translate("Cancel"),CATALOGS[id].Cancel);
      if(id!=="en")assert.equal((await readFile(join(separate,"display-locale.txt"),"utf8")).trim(),id);
    }
    const missing=createLocaleController(join(root,"missing"),join(root,"unused"));
    assert.equal(missing.setLocale("he"),false);
    assert.equal(missing.locale,"en");
  }finally{await rm(root,{recursive:true,force:true});}
});
test("locale IPC uses the same trusted sender check and is separate from consent",async()=>{
  const main=await readFile(new URL("../desktop/electron-ipc/main.js",import.meta.url),"utf8");
  const preload=await readFile(new URL("../desktop/electron-ipc/preload.js",import.meta.url),"utf8");
  for(const channel of ["locale-get","locale-set"]){
    const body=main.slice(main.indexOf('ipcMain.handle("quotaops:'+channel+'"'));
    assert.match(body.split("\n").slice(0,4).join("\n"),/isTrustedIpcSender\(event, trustedSender\)/);
    assert.ok(preload.includes('ipcRenderer.invoke("quotaops:'+channel+'"'));
  }
  assert.match(main,/defaultId: 0/);
  assert.match(main,/if \(choice\.response !== 1\) return "cancelled"/);
});
