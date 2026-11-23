// A path worker entry for tests (#288): blocks while loading, before it says it is ready: it
// leaves `<workerData.fifo>.entered` and opens that FIFO for reading (a real syscall that blocks
// until a writer comes).
import { closeSync, openSync, writeFileSync } from "node:fs";
import { workerData } from "node:worker_threads";

const { fifo } = workerData as { readonly fifo: string };
writeFileSync(`${fifo}.entered`, "");
closeSync(openSync(fifo, "r"));
