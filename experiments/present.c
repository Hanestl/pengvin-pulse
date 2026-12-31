#include "collector.h"

int main(void) {
  VkSwapchainKHR chains[] = {(VkSwapchainKHR)(uintptr_t)1,
                             (VkSwapchainKHR)(uintptr_t)2};
  Stream s = {.chain = chains[1], .domain = VK_TIME_DOMAIN_CLOCK_MONOTONIC_KHR};
  VkResult results[] = {VK_SUCCESS, VK_SUBOPTIMAL_KHR};
  VkPresentInfoKHR p = {
      .swapchainCount = 2, .pSwapchains = chains, .pResults = results};
  VkPastPresentationTimingInfoEXT info = {.swapchain = s.chain};
  VkPresentStageTimeEXT stage = {
      .stage = VK_PRESENT_STAGE_IMAGE_FIRST_PIXEL_OUT_BIT_EXT};
  VkPastPresentationTimingEXT r = {.reportComplete = VK_TRUE,
                                   .timeDomain = s.domain,
                                   .presentStageCount = 1,
                                   .pPresentStages = &stage};
  VkPastPresentationTimingPropertiesEXT out = {.presentationTimingCount = 1,
                                               .pPresentationTimings = &r};
  for (uint64_t i = 1; i <= 2400; i++) {
    submitted(&s, &p, VK_SUCCESS, i * 8000000);
    stage.time = i % 2 ? 0 : i * 8000000;
    feedback(&s, VK_SUCCESS, &info, &out);
  }
  assert(s.submitted.count == N && s.displayed.count == N);
  assert(rate(&s.submitted, 0) == 125 && rate(&s.displayed, 0) == 62.5);
  assert(rate(&s.displayed, 1) == 62.5);
  results[1] = VK_ERROR_OUT_OF_DATE_KHR;
  submitted(&s, &p, VK_SUCCESS, stage.time + 1);
  r.reportComplete = VK_FALSE;
  stage.time++;
  feedback(&s, VK_SUCCESS, &info, &out);
  assert(s.submitted.timestamp == stage.time - 1 &&
         s.displayed.timestamp == stage.time - 1);
  printf("Synthetic: submitted %.1f, shown %.1f, shown 1%% low %.1f\n",
         rate(&s.submitted, 0), rate(&s.displayed, 0), rate(&s.displayed, 1));
}
