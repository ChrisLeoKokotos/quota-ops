// Main-process-only locale preference. The renderer can select one of eight
// values, never a path, arbitrary contents, or a privileged command.
const fs=require("node:fs");
const path=require("node:path");
const {randomUUID}=require("node:crypto");
const LOCALES=Object.freeze(["en","el","de","fr","es","bg","tr","he"]);
const validLocale=value=>typeof value==="string"&&LOCALES.includes(value);
function createLocaleController(catalogRoot,userData){
  const preference=path.join(userData,"display-locale.txt");
  const load=locale=>{
    if(!validLocale(locale))return null;
    try{
      const file=path.join(catalogRoot,locale+".json");
      if(fs.statSync(file).size>256*1024)return null;
      const catalog=JSON.parse(fs.readFileSync(file,"utf8"));
      return catalog&&typeof catalog==="object"&&!Array.isArray(catalog)&&Object.values(catalog).every(value=>typeof value==="string")?catalog:null;
    }catch{return null;}
  };
  let locale="en";
  let catalog=load("en")??Object.create(null);
  try{
    if(fs.statSync(preference).size<=16){
      const stored=fs.readFileSync(preference,"utf8").trim();
      const saved=load(stored);
      if(saved){locale=stored;catalog=saved;}
    }
  }catch{/* fresh or unreadable preference */}
  let lastWrite=0;
  return {
    get locale(){return locale;},
    translate(key,values={}){
      const text=Object.hasOwn(catalog,key)?catalog[key]:key;
      return text.replace(/\{([a-z]+)\}/g,(whole,name)=>Object.hasOwn(values,name)?String(values[name]):whole);
    },
    setLocale(next){
      if(!validLocale(next))return false;
      if(next===locale)return true;
      if(Date.now()-lastWrite<100)return false;
      const replacement=load(next);
      if(!replacement)return false;
      const temp=preference+"."+randomUUID()+".tmp";
      try{
        fs.mkdirSync(userData,{recursive:true});
        fs.writeFileSync(temp,next+"\n",{flag:"wx",mode:0o600});
        fs.renameSync(temp,preference);
        locale=next;catalog=replacement;lastWrite=Date.now();
        return true;
      }catch{return false;}
      finally{try{fs.rmSync(temp,{force:true});}catch{/* bounded temp cleanup */}}
    },
  };
}
module.exports={validLocale,createLocaleController};
