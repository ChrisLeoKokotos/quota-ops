// Local-only reproducible artifact measurement. No account data, no network.
import { stat, readdir, readFile, writeFile } from "node:fs/promises";
import { resolve, join, relative } from "node:path";
import { execFileSync } from "node:child_process";
import { gzipSync } from "node:zlib";

const [mode,file]=process.argv.slice(2);
if(!["capture","compare"].includes(mode)||!file)throw Error("Usage: node scripts/measure-localization-size.mjs capture|compare <report.json>");
async function treeBytes(root){
  let bytes=0,files=0;
  const walk=async dir=>{
    for(const entry of await readdir(dir,{withFileTypes:true})){
      const path=join(dir,entry.name);
      if(entry.isSymbolicLink())throw Error("Refusing symlink in measured artifact");
      if(entry.isDirectory())await walk(path);
      else if(entry.isFile()){bytes+=(await stat(path)).size;files++;}
    }
  };
  await walk(root);
  return {bytes,files};
}
const root=process.cwd();
const head=execFileSync("git",["rev-parse","HEAD"],{encoding:"utf8"}).trim();
const installer=join(root,"release","windows","QuotaOps-Setup-0.2.0-x64.exe");
const unpacked=join(root,"release","windows","win-unpacked");
const renderer=join(root,"desktop","static-dist");
const catalogs=join(root,"lib","i18n");
const report={schema:1,head,installerBytes:(await stat(installer)).size,unpacked:await treeBytes(unpacked),renderer:await treeBytes(renderer),catalogBytes:0,catalogGzipBytes:0};
let names=[];
try{names=await readdir(catalogs);}catch(e){if(e.code!=="ENOENT")throw e;}
for(const name of names.filter(n=>/^(en|el|de|fr|es|bg|tr|he)\.json$/.test(n))){
  const content=await readFile(join(catalogs,name));
  report.catalogBytes+=content.length;
  report.catalogGzipBytes+=gzipSync(content).length;
}
if(mode==="capture"){
  await writeFile(resolve(file),JSON.stringify(report,null,2)+"\n",{flag:"wx"});
  console.log(JSON.stringify(report,null,2));
}else{
  const baseline=JSON.parse(await readFile(resolve(file),"utf8"));
  if(baseline.schema!==1||baseline.head===head||baseline.head!=="261c004891185dcb89f9fef277249a34a7c2d873")throw Error("Expected baseline commit 261c004, different from candidate.");
  const pairs=[["installer",baseline.installerBytes,report.installerBytes],["unpacked",baseline.unpacked.bytes,report.unpacked.bytes],["renderer",baseline.renderer.bytes,report.renderer.bytes]];
  console.log(JSON.stringify({baseline,candidate:report,delta:pairs.map(([name,before,after])=>({name,before,after,deltaBytes:after-before,deltaPercent:100*(after-before)/before}))},null,2));
}
