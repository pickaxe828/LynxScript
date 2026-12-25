// Run this script with `deno run -A src/lib/gen/stdlib_gen.ts > src/lib/primitive.lxs`
// This script is used to generate the primitive functions, based on the schema.json file from CatLua.

import { dirname, fromFileUrl, join } from "https://deno.land/std@0.224.0/path/mod.ts";

const currentDir = dirname(fromFileUrl(import.meta.url));
const schemaPath = join(currentDir, "./schema.json");

const content = await Deno.readTextFile(schemaPath);
const schema = JSON.parse(content);
const actions = schema.actions;

for (const key in actions) {
  const params: string[] = []
  let param_count = 0
  const base_param_str = "param"

  const incr_and_get = () => {
    const param = `${base_param_str}_${param_count}`;
    params.push(param);
    param_count += 1;
    return param;
  }

  const action = actions[key];
  // console.log(key, action.text);
  const param_str = `${action.text.map((text_item: string | {t: string})=>{
    if (typeof text_item === "string") {
      // Raw strings can't contain double quotes
      return `#"${text_item.replaceAll('"', "'")}"`;
    } else {
      return incr_and_get();
    }
  }).join(", ")}`;
  console.log(`#[export_as("${key}")]
#[inline]
function ${key.toLowerCase()}(${params.join(", ")}) {
  #${action.id}(${param_str});
}
`)
}
