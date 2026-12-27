import { host, mount, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";

type OcrParams = { text?: string };

function OcrEditor() {
  const params = host.params as OcrParams;
  const value = signal(params.text ?? "");
  const busy = signal(false);

  async function finish(action: "copy" | "close") {
    if (busy()) return;
    busy.set(true);
    try {
      await host.call(action, action === "copy" ? value() : "");
    } catch (_) {
      busy.set(false);
    }
  }

  return (
    <View class="flex-1 bg-[#f6f7fb] p-5 gap-4">
      <View class="gap-1">
        <Text class="text-xl font-bold text-[#172033]">识别结果</Text>
        <Text class="text-xs text-[#64748b]">请检查排版和文字，确认后再复制到剪贴板</Text>
      </View>
      <View class="flex-1 rounded-xl border border-[#dfe4f2] bg-white p-3">
        <Input
          testID="ocr-text"
          accessibilityLabel="可编辑识别结果"
          multiline
          value={value()}
          onChange={({ value: next }: { value: string }) => value.set(next)}
          selectTextOnFocus
          class="flex-1 w-full text-sm text-[#202943]"
        />
      </View>
      <View class="flex-row items-center justify-between">
        <Text class="text-xs text-[#64748b]">关闭不会修改剪贴板</Text>
        <View class="flex-row gap-2">
          <Button
            accessibilityLabel="关闭识别结果"
            disabled={busy()}
            class="h-10 w-[88px] shrink-0 rounded-lg border border-[#dfe4f2] bg-white px-5 items-center justify-center"
            onPress={() => finish("close")}
          >
            <Text class="text-sm font-medium text-[#475569] whitespace-nowrap">关闭</Text>
          </Button>
          <Button
            accessibilityLabel="复制识别结果"
            disabled={busy()}
            class="h-10 w-[88px] shrink-0 rounded-lg bg-[#5145ee] px-5 items-center justify-center hover:bg-[#4338ca]"
            onPress={() => finish("copy")}
          >
            <Text class="text-sm font-semibold text-white whitespace-nowrap">复制</Text>
          </Button>
        </View>
      </View>
    </View>
  );
}

mount(OcrEditor);
