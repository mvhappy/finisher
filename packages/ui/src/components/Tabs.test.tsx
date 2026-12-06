import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { heightClasses } from "../../test/support/classes.ts";
import { Tab, TabList, TabPanel, Tabs } from "./Tabs.tsx";

it("a tab is as high as a medium control, and nothing else sets its height", () => {
  render(
    <Tabs defaultValue="clips">
      <TabList>
        <Tab value="clips">Clips</Tab>
      </TabList>
      <TabPanel value="clips">The clips</TabPanel>
    </Tabs>,
  );

  expect(heightClasses(screen.getByRole("tab", { name: "Clips" }))).toEqual(["h-(--control-md)"]);
});
