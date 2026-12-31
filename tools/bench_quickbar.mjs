// Vite builds a test-only entry with the real renderer in lexical scope.
// Executed once, at the end of an isolated WebView2 session. No provider calls.
import {build} from "vite";
import {writeFileSync} from "node:fs";
import {join} from "node:path";

const probe = String.raw`
window.runCardProbe=()=>{
  stage.dataset.view="card";
  pillBar.hidden=true;
  answerCard.hidden=false;
  const answer="**Heading**\n\n- first\n- second\n\nExample <img src=x> \n".repeat(5);
  for(let i=0;i<80;i++) turns.push({answer:answer+i,question:"q"+i,latencyMs:0});
  renderTurnsInCard();
  const original=cardBody.firstChild;
  const times=[];
  for(let i=0;i<15;i++){
    const start=performance.now();
    renderLoadingInCard("pending");
    turns.push({answer:"next"+i,question:"q",latencyMs:0});
    renderTurnsInCard();
    times.push(performance.now()-start);
  }
  renderNoticeInCard("test",{showRetry:true});
  const stable=original===cardBody.firstChild;
  if(cardBody.querySelectorAll(".md").length!==95 || cardBody.querySelector("img,.shimmer") ||
     !cardBody.querySelector(".notice-box") || !cardBody.textContent.includes("next14")) throw Error("card history mismatch");
  turns=[];
  renderLoadingInCard();
  if(cardBody.querySelector(".md,.notice-box")) throw Error("stale card history");
  return {times,stable};
};
`;
const result=await build({configFile:false,logLevel:"error",
  plugins:[{name:"card-probe",enforce:"pre",transform(code,id){
    if(id.endsWith("/src/quickbar.ts")) return code+"\n"+probe;
  }}],
  build:{write:false,target:"es2022",lib:{entry:process.argv[2] || "src/quickbar.ts",name:"CardProbe",formats:["iife"]}}
});
writeFileSync(join(process.env.CARGO_TARGET_DIR || "src-tauri/target", "card.local"), [result].flat()[0].output.find(x=>x.type==="chunk").code);
