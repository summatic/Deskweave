/** The ways the window is drawn, whatever its theme. No DOM here, so that the tests can check them. */
export interface Look {
  id: "plain" | "glass" | "glow" | "clear";
  name: string;
  hint: string;
  /** Whether the desktop shows through the window. */
  seeThrough: boolean;
}

export const LOOKS: Look[] = [
  { id: "glass", name: "유리", hint: "메뉴와 옆 패널에 배경화면이 비칩니다. 대화와 작업면은 불투명합니다.", seeThrough: true },
  { id: "glow", name: "빛", hint: "떠 있는 패널과 빛나는 선만 있고 배경화면은 비치지 않습니다.", seeThrough: false },
  { id: "clear", name: "전부 투명", hint: "대화까지 비칩니다. 배경화면에 따라 글자가 잘 안 보일 수 있습니다.", seeThrough: true },
  { id: "plain", name: "기본", hint: "투명과 빛 없이 선으로만 나눕니다.", seeThrough: false },
];

/** The look for a saved choice. Nothing saved, or anything unknown, gives the first. */
export const lookFor = (choice: string | null): Look => LOOKS.find(({ id }) => id === choice) ?? LOOKS[0];
