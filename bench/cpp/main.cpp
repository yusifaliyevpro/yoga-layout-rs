// The same cases as in the Rust programs, with the original Yoga.
#include <yoga/Yoga.h>

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <vector>

using Clock = std::chrono::steady_clock;

template <typename Run>
static void measure(const char* name, Run run) {
  const auto warmUp = Clock::now();
  while (Clock::now() - warmUp < std::chrono::milliseconds(100)) {
    run();
  }
  const auto begin = Clock::now();
  std::vector<double> times;
  while (Clock::now() - begin < std::chrono::milliseconds(400)) {
    const auto start = Clock::now();
    run();
    times.push_back(std::chrono::duration<double, std::micro>(Clock::now() - start).count());
  }
  std::sort(times.begin(), times.end());
  std::printf("%s\t%f\n", name, times[times.size() / 2]);
}

static YGSize fill(YGNodeConstRef, float width, YGMeasureMode widthMode, float height, YGMeasureMode heightMode) {
  return YGSize{widthMode == YGMeasureModeUndefined ? 10 : width, heightMode == YGMeasureModeUndefined ? 10 : height};
}

static void layout(YGNodeRef root) {
  YGNodeCalculateLayout(root, YGUndefined, YGUndefined, YGDirectionLTR);
}

static void huge(YGNodeRef parent, int depth) {
  for (int i = 0; i < 10; i++) {
    const YGNodeRef child = YGNodeNew();
    if (depth % 2 == 1) {
      YGNodeStyleSetFlexDirection(child, YGFlexDirectionRow);
    }
    YGNodeStyleSetFlexGrow(child, 1);
    YGNodeStyleSetWidth(child, 10);
    YGNodeStyleSetHeight(child, 10);
    YGNodeInsertChild(parent, child, 0);
    if (depth < 3) {
      huge(child, depth + 1);
    }
  }
}

int main() {
  measure("Stack with flex", [] {
    const YGNodeRef root = YGNodeNew();
    YGNodeStyleSetWidth(root, 100);
    YGNodeStyleSetHeight(root, 100);
    for (int i = 0; i < 10; i++) {
      const YGNodeRef child = YGNodeNew();
      YGNodeSetMeasureFunc(child, fill);
      YGNodeStyleSetFlex(child, 1);
      YGNodeInsertChild(root, child, 0);
    }
    layout(root);
    YGNodeFreeRecursive(root);
  });
  measure("Align stretch in undefined axis", [] {
    const YGNodeRef root = YGNodeNew();
    for (int i = 0; i < 10; i++) {
      const YGNodeRef child = YGNodeNew();
      YGNodeStyleSetHeight(child, 20);
      YGNodeSetMeasureFunc(child, fill);
      YGNodeInsertChild(root, child, 0);
    }
    layout(root);
    YGNodeFreeRecursive(root);
  });
  measure("Nested flex", [] {
    const YGNodeRef root = YGNodeNew();
    for (int i = 0; i < 10; i++) {
      const YGNodeRef child = YGNodeNew();
      YGNodeStyleSetFlex(child, 1);
      YGNodeInsertChild(root, child, 0);
      for (int ii = 0; ii < 10; ii++) {
        const YGNodeRef grandchild = YGNodeNew();
        YGNodeSetMeasureFunc(grandchild, fill);
        YGNodeStyleSetFlex(grandchild, 1);
        YGNodeInsertChild(child, grandchild, 0);
      }
    }
    layout(root);
    YGNodeFreeRecursive(root);
  });
  measure("Huge nested layout", [] {
    const YGNodeRef root = YGNodeNew();
    huge(root, 0);
    layout(root);
    YGNodeFreeRecursive(root);
  });

  const YGNodeRef root = YGNodeNew();
  huge(root, 0);
  layout(root);
  YGNodeRef leaf = root;
  while (YGNodeGetChildCount(leaf) > 0) {
    leaf = YGNodeGetChild(leaf, 5);
  }
  float width = 10;
  measure("Change one node of the huge layout", [&] {
    width = 21 - width;
    YGNodeStyleSetWidth(leaf, width);
    layout(root);
  });
  YGNodeFreeRecursive(root);
}
