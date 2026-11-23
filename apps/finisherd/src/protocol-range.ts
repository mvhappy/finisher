// The protocol range this server speaks (arch D39, spec §3.6): the hello, the WebSocket upgrade,
// its 426 answers and the environment descriptor all read this one value.
import { PROTOCOL_MIN, PROTOCOL_VERSION, type ProtocolRange } from "@finisher/contracts";

export const SERVER_PROTOCOL: ProtocolRange = { min: PROTOCOL_MIN, max: PROTOCOL_VERSION };
