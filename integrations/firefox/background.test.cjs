"use strict";
const assert = require("node:assert/strict");
const p = require("./background.js");
const token = "a".repeat(32);
function fixture({host=true, danger="safe", outcome="WR1 ok", size=64, state="complete"}={}) {
  let calls=[],listeners=new Set();
  return {calls,listeners,api:{
    runtime:{sendNativeMessage: async (name, message)=>{
      calls.push([name,message]);
      if (!host) throw Error("Native host not installed");
      return message==="WR1 ping"?"WR1 ready":outcome;
    }},
    downloads:{
      download:async (options)=>{calls.push(options);return 7;},
      search:async ()=>[{id:7,state,danger,fileSize:size,exists:true,filename:"C:\\Users\\Test\\Downloads\\WinRust image staging\\"+token+"\\image.bin"}],
      onChanged:{addListener:fn=>listeners.add(fn),removeListener:fn=>listeners.delete(fn)}
    }
  }};
}
(async()=>{
  assert.equal(p.unhex(p.hex("foto 🐟")), "foto 🐟");
  assert.equal(p.imageUrl("file:///C:/test"),null);
  assert.equal(p.imageUrl("blob:https://example.com/test"),null);
  assert.throws(()=>p.stagedName("../escape"));
  assert.equal(p.nameFor(new URL("https://a.test/%2e%2e%2Fpic.png")),".._pic.png");
  let live=fixture();assert.equal(await p.saveImage(live.api,"https://a.test/pic.png",{cookieStoreId:"firefox-default"},token),"ok");
  assert.equal(live.calls.length,3);assert.equal(live.calls[1].saveAs,false);assert.equal(live.calls[1].cookieStoreId,"firefox-default");assert.equal(live.calls[1].filename,p.stagedName(token));assert.equal(live.listeners.size,0);
  live=fixture({host:false});await assert.rejects(p.saveImage(live.api,"https://a.test/pic.png",{cookieStoreId:"firefox-default"},token));assert.equal(live.calls.length,1);
  live=fixture({danger:"uncommon"});await assert.rejects(p.saveImage(live.api,"https://a.test/pic.png",{cookieStoreId:"firefox-default"},token));assert.equal(live.calls.length,2);
  live=fixture({size:33*1024*1024});await assert.rejects(p.saveImage(live.api,"https://a.test/pic.png",{cookieStoreId:"firefox-default"},token));assert.equal(live.calls.length,2);
  live=fixture({state:"interrupted"});await assert.rejects(p.saveImage(live.api,"https://a.test/pic.png",{cookieStoreId:"firefox-default"},token));
  live=fixture({outcome:"WR1 cancel"});assert.equal(await p.saveImage(live.api,"https://a.test/pic.png",{cookieStoreId:"firefox-default"},token),"cancel");
  live=fixture();await assert.rejects(p.saveImage(live.api,"https://a.test/pic.png",{incognito:true},token));assert.equal(live.calls.length,0);
  live=fixture();await assert.rejects(p.saveImage(live.api,"https://a.test/pic.png",{cookieStoreId:"firefox-container-1"},token));assert.equal(live.calls.length,0);
  console.log("Firefox picker protocol and download regressions passed");
})().catch(error=>{console.error(error);process.exitCode=1;});
