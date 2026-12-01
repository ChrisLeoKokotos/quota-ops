import assert from "node:assert/strict";
import test from "node:test";
import { buildOverviewCapacity, buildOverviewTokens } from "../lib/workspace-overview.ts";
import { localDayKey, type TokenAnalyticsSnapshot, type TokenScanStatus } from "../lib/token-analytics.ts";
import type { QuotaAccount } from "../lib/quota.ts";
const now = new Date(2026, 11, 1, 12).getTime();
const iso = (offset: number) => new Date(now + offset).toISOString();
const hour = 3600000;
const account = (id: string, short: number, weekly: number): QuotaAccount => ({
  id,label:id,provider:"claude",plan:"Test",source:"collector",updatedAt:iso(-60000),
  windows:[{id:"short",label:"5-hour",usedPercent:short,resetAt:iso(hour)},
    {id:"weekly",label:"Weekly",usedPercent:weekly,resetAt:iso(24*hour)}],
});
test("overview uses the most-used window, not the mean, and sorts known resets",()=>{
  const result=buildOverviewCapacity([account("A",15,100),account("B",90,10),account("C",10,20)],[],["A","B","C"],"connected",now);
  assert.deepEqual(result.counts,{available:1,low:1,limited:1,attention:0});
  assert.equal(result.rows[0]?.window?.id,"weekly");
  assert.equal(result.rows[0]?.window?.usedPercent,100);
  assert.equal(result.rows[1]?.window?.id,"short");
  assert.equal(result.resets.length,5);
  assert.equal(result.resetCount,6);
  assert.equal(result.resets[0]?.at,now+hour);
  assert.ok(result.resets.every((item,i,arr)=>!i||item.at>=arr[i-1]!.at));
});
test("stale, offline, failed, past-reset and malformed readings never look available or imply a reset",()=>{
  const stale={...account("stale",0,0),updatedAt:iso(-hour)};
  const expired=account("expired",100,1);expired.windows[0]!.resetAt=iso(-hour);
  const invalid=account("invalid",0,0);invalid.windows[0]!.usedPercent=NaN;
  const unknown=account("unknown",5,0);unknown.windows[0]!.resetAt=null;
  const rows=[stale,expired,invalid,unknown,account("failed",0,0)];
  const result=buildOverviewCapacity(rows,[],["stale","expired","invalid","unknown"],"connected",now);
  assert.equal(result.counts.attention,5);
  assert.ok(result.rows.every(row=>row.window===null));
  assert.equal(result.resets.length,0);
  assert.equal(buildOverviewCapacity([account("offline",0,0)],[],["offline"],"offline",now).counts.available,0);
});
test("fresh collector zero with no reset follows existing policy; manual unknown does not",()=>{
  const a=account("zero",0,0);a.windows[0]!.resetAt=null;
  const b={...a,id:"manual",source:"manual" as const};
  const result=buildOverviewCapacity([a,b],[],["zero"],"connected",now);
  assert.equal(result.counts.available,1);assert.equal(result.counts.attention,1);
  assert.equal(result.resets.length,1);
});
test("preview is bounded and status-only accounts are included without duplicate counts",()=>{
  const a=Array.from({length:10},(_,i)=>account(String(i),i,i));
  const result=buildOverviewCapacity(a,[{id:"new",label:"New",status:"configured",account:null,checkedAt:iso(0),message:null},{id:"0",label:"Duplicate",status:"configured",account:null,checkedAt:iso(0),message:null}],a.map(x=>x.id),"connected",now);
  assert.equal(result.total,11);assert.equal(result.rows.length,6);assert.equal(result.counts.attention,1);assert.equal(result.rows[0]?.id,"new");
});
const totals={inputTokens:100,outputTokens:20,cacheReadTokens:80,cacheWriteTokens:0,totalTokens:200};
const status: TokenScanStatus={state:"ready",scannedAt:iso(-1000),pending:false};
const snapshot: TokenAnalyticsSnapshot={generatedAt:iso(-1000),scope:"locally_observed",totals,providers:[{provider:"claude",totals}],daily:[{date:localDayKey(new Date(now)),provider:"claude",...totals},{date:localDayKey(new Date(now-hour*24)),provider:"claude",...totals},{date:localDayKey(new Date(now+hour*24)),provider:"claude",...totals}],sources:[{source:"claude-code",provider:"claude",state:"ok",files:1,message:null}]};
test("today counts exact local-day buckets and separates generated from processed",()=>{
  const result=buildOverviewTokens(snapshot,status,"connected",now);
  assert.deepEqual(result.totals,totals);assert.equal(result.partial,false);
});
test("token previews fail closed on disabled, offline, unavailable or old scans even with cached totals",()=>{
  for(const [state,connection] of [["disabled","connected"],["unavailable","connected"],["ready","offline"],["ready","checking"]] as const){
    assert.equal(buildOverviewTokens(snapshot,{...status,state},connection,now).totals,null);
  }
  assert.equal(buildOverviewTokens(snapshot,{...status,scannedAt:iso(-24*hour)},"connected",now).totals,null);
  assert.equal(buildOverviewTokens({...snapshot,daily:[]},status,"connected",now).totals,null);
  assert.equal(buildOverviewTokens({...snapshot,sources:[{...snapshot.sources[0]!,state:"not_found"}]},status,"connected",now).totals,null);
});
test("partial coverage is explicit and unsafe totals are withheld",()=>{
  const p={...snapshot,sources:[...snapshot.sources,{source:"codex" as const,provider:"openai" as const,state:"not_found" as const,files:0,message:null}]};
  assert.equal(buildOverviewTokens(p,status,"connected",now).partial,true);
  assert.equal(buildOverviewTokens(snapshot,{...status,pending:true},"connected",now).partial,true);
  const bad={...snapshot,daily:[{...snapshot.daily[0]!,totalTokens:Number.MAX_SAFE_INTEGER+1}]};
  assert.equal(buildOverviewTokens(bad,status,"connected",now).totals,null);
});
