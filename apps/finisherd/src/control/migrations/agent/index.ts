// The agent chain's migrations, in order (`agent/store.ts` registers them).
import { agent0001 } from "./0001.ts";
import { agent0002 } from "./0002.ts";
import { agent0003 } from "./0003.ts";
import { agent0004 } from "./0004.ts";
import { agent0005 } from "./0005.ts";
import { agent0006 } from "./0006.ts";
import { agent0007 } from "./0007.ts";
import { agent0008 } from "./0008.ts";
import { agent0009 } from "./0009.ts";
import { agent0010 } from "./0010.ts";
import { agent0011 } from "./0011.ts";
import { agent0012 } from "./0012.ts";
import { agent0013 } from "./0013.ts";
import { agent0014 } from "./0014.ts";
import { agent0015 } from "./0015.ts";
import { agent0016 } from "./0016.ts";
import { agent0017 } from "./0017.ts";
import { agent0018 } from "./0018.ts";
import { agent0019 } from "./0019.ts";
import { agent0020 } from "./0020.ts";
import { agent0021 } from "./0021.ts";
import { agent0022 } from "./0022.ts";
import { agent0023 } from "./0023.ts";
import { agent0024 } from "./0024.ts";
import { agent0025 } from "./0025.ts";

export const AGENT_MIGRATIONS = [agent0001, agent0002, agent0003, agent0004, agent0005, agent0006, agent0007, agent0008, agent0009, agent0010, agent0011, agent0012, agent0013, agent0014, agent0015, agent0016, agent0017, agent0018, agent0019, agent0020, agent0021, agent0022, agent0023, agent0024, agent0025] as const;
