import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import test from "node:test";

const fonts = [[400,"Regular","0bda228ade88b0bb5aac7da2c881d0c3f64d0817"],[500,"Medium","a590f5c3e4902a7cb10f4bbc5da0e65e667f7950"],[600,"SemiBold","c30ad104723a0e6e00e54768626cb02c5fdf6aee"],[700,"Bold","1982f38ab21303459aa1155265052ca599fa58d1"]] as const;
test("Poppins trial ships four original local font faces and the OFL license",async()=>{
  const css=await readFile(new URL("../app/globals.css",import.meta.url),"utf8");
  assert.match(css,/font-family: "Poppins", Inter, ui-sans-serif, system-ui/);
  const license=await readFile(new URL("../public/fonts/poppins/OFL.txt",import.meta.url),"utf8");
  assert.match(license,/SIL OPEN FONT LICENSE/);
  assert.match(license,/Poppins Project Authors/);
  for(const [weight,name,expected] of fonts){
    const file=await readFile(new URL("../public/fonts/poppins/Poppins-"+name+".ttf",import.meta.url));
    assert.equal(file.readUInt32BE(0),0x00010000);
    const blob=createHash("sha1").update("blob "+file.length+"\0").update(file).digest("hex");
    assert.equal(blob,expected,"original upstream font blob");
    const face=css.split("@font-face").find(rule=>rule.includes('src: url("/fonts/poppins/Poppins-'+name+'.ttf")'));
    assert.ok(face);
    assert.ok(face.includes("font-weight: "+weight+";"));
    assert.ok(face.includes('font-family: "Poppins";'));
  }
  assert.doesNotMatch(css,/fonts\.googleapis\.com|fonts\.gstatic\.com|@import\s+url/);
});
