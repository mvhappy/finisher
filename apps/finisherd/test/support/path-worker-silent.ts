// A path worker entry for tests (#288): stays alive and never says it is ready.
setInterval(() => {}, 1 << 30);
