// Offline collector prototype. No loader registration and no extra timing queries.
// Each stream owns one swapchain, with a single externally synchronized writer.
#include <vulkan/vulkan_core.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

enum { N = 1024 };
typedef struct {
    uint64_t timestamp, delta[N];
    size_t count, cursor;
} Ring;

typedef struct {
    VkSwapchainKHR chain;
    VkTimeDomainKHR domain;
    uint64_t domain_id;
    Ring submitted, displayed;
} Stream;

static void push(Ring *r, uint64_t ns) {
    if (!ns || ns <= r->timestamp) return;
    if (r->timestamp) {
        r->delta[r->cursor] = ns - r->timestamp;
        r->cursor = (r->cursor + 1) % N;
        if (r->count < N) r->count++;
    }
    r->timestamp = ns;
}

// Consume only the caller’s results, without touching queue or swapchain state.
static void submitted(Stream *s, const VkPresentInfoKHR *p, VkResult status, uint64_t ns) {
    for (uint32_t i = 0; i < p->swapchainCount; i++) {
        if (p->pSwapchains[i] != s->chain) continue;
        VkResult code = p->pResults ? p->pResults[i] : status;
        if (code == VK_SUCCESS || code == VK_SUBOPTIMAL_KHR) push(&s->submitted, ns);
    }
}

static int compare(const void *a, const void *b) {
    const uint64_t x = *(const uint64_t *)a, y = *(const uint64_t *)b;
    return (x > y) - (x < y);
}

static void feedback(Stream *s, VkResult result, const VkPastPresentationTimingInfoEXT *info,
                     const VkPastPresentationTimingPropertiesEXT *out) {
    if ((result != VK_SUCCESS && result != VK_INCOMPLETE) || info->swapchain != s->chain
        || !out->pPresentationTimings) return;
    uint64_t times[N];
    size_t n = 0;
    if (out->presentationTimingCount > N) return;
    for (uint32_t i = 0; i < out->presentationTimingCount; i++) {
        const VkPastPresentationTimingEXT *r = &out->pPresentationTimings[i];
        if (!r->reportComplete || !r->pPresentStages || r->timeDomain != s->domain
            || r->timeDomainId != s->domain_id) continue;
        for (uint32_t j = 0; j < r->presentStageCount; j++) {
            const VkPresentStageTimeEXT *stage = &r->pPresentStages[j];
            if (stage->stage == VK_PRESENT_STAGE_IMAGE_FIRST_PIXEL_OUT_BIT_EXT && stage->time) {
                times[n++] = stage->time;
                break;
            }
        }
    }
    qsort(times, n, sizeof(*times), compare);
    for (size_t i = 0; i < n; i++) push(&s->displayed, times[i]);
}

static double rate(const Ring *r, int low) {
    if (!r->count || (low && r->count < 100)) return 0;
    uint64_t sorted[N];
    for (size_t i = 0; i < r->count; i++) sorted[i] = r->delta[i];
    if (low) {
        qsort(sorted, r->count, sizeof(*sorted), compare);
        return 1e9 / sorted[r->count - r->count/100];
    }
    double sum = 0;
    for (size_t i = 0; i < r->count; i++) sum += sorted[i];
    return 1e9 * r->count / sum;
}

int main(void) {
    VkSwapchainKHR chains[] = {(VkSwapchainKHR)(uintptr_t)1, (VkSwapchainKHR)(uintptr_t)2};
    Stream s = {.chain = chains[1], .domain = VK_TIME_DOMAIN_CLOCK_MONOTONIC_KHR};
    VkResult results[] = {VK_SUCCESS, VK_SUBOPTIMAL_KHR};
    VkPresentInfoKHR p = {.swapchainCount=2, .pSwapchains=chains, .pResults=results};
    VkPastPresentationTimingInfoEXT info = {.swapchain=s.chain};
    VkPresentStageTimeEXT stage = {.stage=VK_PRESENT_STAGE_IMAGE_FIRST_PIXEL_OUT_BIT_EXT};
    VkPastPresentationTimingEXT r = {.reportComplete=VK_TRUE, .timeDomain=s.domain,
        .presentStageCount=1, .pPresentStages=&stage};
    VkPastPresentationTimingPropertiesEXT out = {.presentationTimingCount=1, .pPresentationTimings=&r};
    for (uint64_t i=1; i<=2400; i++) {
        submitted(&s, &p, VK_SUCCESS, i*8000000);
        stage.time = i%2 ? 0 : i*8000000;
        feedback(&s, VK_SUCCESS, &info, &out);
    }
    assert(s.submitted.count == N && s.displayed.count == N);
    assert(rate(&s.submitted, 0) == 125 && rate(&s.displayed, 0) == 62.5);
    assert(rate(&s.displayed, 1) == 62.5);
    results[1] = VK_ERROR_OUT_OF_DATE_KHR;
    submitted(&s, &p, VK_SUCCESS, stage.time+1);
    r.reportComplete=VK_FALSE; stage.time++;
    feedback(&s, VK_SUCCESS, &info, &out);
    assert(s.submitted.timestamp == stage.time-1 && s.displayed.timestamp == stage.time-1);
    printf("Synthetic: submitted %.1f, shown %.1f, shown 1%% low %.1f\n",
           rate(&s.submitted,0), rate(&s.displayed,0), rate(&s.displayed,1));
}
