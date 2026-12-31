// Explicit research layer for one instance and one device. No implicit
// activation.
#define _POSIX_C_SOURCE 200809L
#include "collector.h"
#include <pthread.h>
#include <stdatomic.h>
#include <string.h>
#include <time.h>
#include <vulkan/vk_layer.h>

static atomic_bool have_instance, have_device;
static VkInstance instance;
static PFN_vkGetInstanceProcAddr next_i;
static PFN_vkGetDeviceProcAddr next_d;
static PFN_vkQueuePresentKHR present;
static PFN_vkGetPastPresentationTimingEXT timing;
static PFN_vkDestroySwapchainKHR destroy_chain;
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static Stream streams[8];
static Stream *lookup(VkSwapchainKHR chain, int add) {
  Stream *empty = NULL;
  for (size_t i = 0; i < 8; i++) {
    if (streams[i].chain == chain)
      return &streams[i];
    if (!streams[i].chain)
      empty = &streams[i];
  }
  if (add && empty) {
    empty->chain = chain;
    return empty;
  }
  return NULL;
}
static uint64_t now_ns(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
static VKAPI_ATTR VkResult VKAPI_CALL on_present(VkQueue q,
                                                 const VkPresentInfoKHR *p) {
  const uint64_t t = now_ns();
  VkResult rc = present(q, p);
  pthread_mutex_lock(&mutex);
  for (uint32_t i = 0; i < p->swapchainCount; i++) {
    Stream *s = lookup(p->pSwapchains[i], 1);
    if (s)
      submitted(s, p, rc, t);
  }
  pthread_mutex_unlock(&mutex);
  return rc;
}
// Never request feedback ourselves: a second read could consume the host
// records.
static VKAPI_ATTR VkResult VKAPI_CALL
on_timing(VkDevice d, const VkPastPresentationTimingInfoEXT *in,
          VkPastPresentationTimingPropertiesEXT *out) {
  VkResult rc = timing(d, in, out);
  if ((rc == VK_SUCCESS || rc == VK_INCOMPLETE) && out->pPresentationTimings &&
      out->presentationTimingCount) {
    pthread_mutex_lock(&mutex);
    Stream *s = lookup(in->swapchain, 1);
    if (s) {
      const VkPastPresentationTimingEXT *row = out->pPresentationTimings;
      if (s->domain_id != row->timeDomainId || s->domain != row->timeDomain) {
        s->displayed = (Ring){0};
        s->domain = row->timeDomain;
        s->domain_id = row->timeDomainId;
      }
      feedback(s, rc, in, out);
    }
    pthread_mutex_unlock(&mutex);
  }
  return rc;
}
static VKAPI_ATTR void VKAPI_CALL
on_destroy_chain(VkDevice d, VkSwapchainKHR c, const VkAllocationCallbacks *a) {
  if (c) {
    Stream copy = {0};
    pthread_mutex_lock(&mutex);
    Stream *s = lookup(c, 0);
    if (s) {
      copy = *s;
      *s = (Stream){0};
    }
    pthread_mutex_unlock(&mutex);
    if (copy.submitted.count)
      fprintf(stderr,
              "pulse-vk intervals=%zu submit=%.2f submit_low=%.2f "
              "shown_intervals=%zu shown=%.2f shown_low=%.2f\n",
              copy.submitted.count, rate(&copy.submitted, 0),
              rate(&copy.submitted, 1), copy.displayed.count,
              rate(&copy.displayed, 0), rate(&copy.displayed, 1));
  }
  destroy_chain(d, c, a);
}
static VKAPI_ATTR void VKAPI_CALL
on_destroy_device(VkDevice d, const VkAllocationCallbacks *a) {
  PFN_vkDestroyDevice fn = (PFN_vkDestroyDevice)next_d(d, "vkDestroyDevice");
  fn(d, a);
  memset(streams, 0, sizeof streams);
  atomic_store(&have_device, 0);
}
static VKAPI_ATTR void VKAPI_CALL
on_destroy_instance(VkInstance i, const VkAllocationCallbacks *a) {
  PFN_vkDestroyInstance fn =
      (PFN_vkDestroyInstance)next_i(i, "vkDestroyInstance");
  fn(i, a);
  atomic_store(&have_instance, 0);
}
static VKAPI_ATTR VkResult VKAPI_CALL
new_instance(const VkInstanceCreateInfo *ci, const VkAllocationCallbacks *a,
             VkInstance *out) {
  VkLayerInstanceCreateInfo *p = (void *)ci->pNext;
  while (p && (p->sType != VK_STRUCTURE_TYPE_LOADER_INSTANCE_CREATE_INFO ||
               p->function != VK_LAYER_LINK_INFO))
    p = (void *)p->pNext;
  if (!p || !p->u.pLayerInfo || atomic_exchange(&have_instance, 1))
    return VK_ERROR_INITIALIZATION_FAILED;
  next_i = p->u.pLayerInfo->pfnNextGetInstanceProcAddr;
  p->u.pLayerInfo = p->u.pLayerInfo->pNext;
  PFN_vkCreateInstance fn =
      (PFN_vkCreateInstance)next_i(VK_NULL_HANDLE, "vkCreateInstance");
  VkResult rc = fn(ci, a, out);
  if (rc == VK_SUCCESS)
    instance = *out;
  else
    atomic_store(&have_instance, 0);
  return rc;
}
static VKAPI_ATTR VkResult VKAPI_CALL new_device(VkPhysicalDevice pd,
                                                 const VkDeviceCreateInfo *ci,
                                                 const VkAllocationCallbacks *a,
                                                 VkDevice *out) {
  VkLayerDeviceCreateInfo *p = (void *)ci->pNext;
  while (p && (p->sType != VK_STRUCTURE_TYPE_LOADER_DEVICE_CREATE_INFO ||
               p->function != VK_LAYER_LINK_INFO))
    p = (void *)p->pNext;
  if (!p || !p->u.pLayerInfo || atomic_exchange(&have_device, 1))
    return VK_ERROR_INITIALIZATION_FAILED;
  PFN_vkCreateDevice fn =
      (PFN_vkCreateDevice)p->u.pLayerInfo->pfnNextGetInstanceProcAddr(
          instance, "vkCreateDevice");
  next_d = p->u.pLayerInfo->pfnNextGetDeviceProcAddr;
  p->u.pLayerInfo = p->u.pLayerInfo->pNext;
  VkResult rc = fn(pd, ci, a, out);
  if (rc != VK_SUCCESS) {
    atomic_store(&have_device, 0);
    return rc;
  }
  present = (PFN_vkQueuePresentKHR)next_d(*out, "vkQueuePresentKHR");
  timing = (PFN_vkGetPastPresentationTimingEXT)next_d(
      *out, "vkGetPastPresentationTimingEXT");
  destroy_chain =
      (PFN_vkDestroySwapchainKHR)next_d(*out, "vkDestroySwapchainKHR");
  return rc;
}

#define MATCH(api, fn)                                                         \
  if (!strcmp(name, #api))                                                     \
  return (PFN_vkVoidFunction)fn
static PFN_vkVoidFunction intercept(const char *name, PFN_vkVoidFunction down) {
  if (!down)
    return NULL;
  MATCH(vkQueuePresentKHR, on_present);
  MATCH(vkGetPastPresentationTimingEXT, on_timing);
  MATCH(vkDestroySwapchainKHR, on_destroy_chain);
  MATCH(vkDestroyDevice, on_destroy_device);
  return down;
}
static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL device_proc(VkDevice d,
                                                            const char *name) {
  MATCH(vkGetDeviceProcAddr, device_proc);
  return next_d ? intercept(name, next_d(d, name)) : NULL;
}
static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL
instance_proc(VkInstance i, const char *name) {
  MATCH(vkGetInstanceProcAddr, instance_proc);
  MATCH(vkGetDeviceProcAddr, device_proc);
  MATCH(vkCreateInstance, new_instance);
  MATCH(vkDestroyInstance, on_destroy_instance);
  MATCH(vkCreateDevice, new_device);
  return next_i ? intercept(name, next_i(i, name)) : NULL;
}
VKAPI_ATTR VkResult VKAPI_CALL
vkNegotiateLoaderLayerInterfaceVersion(VkNegotiateLayerInterface *v) {
  if (v->loaderLayerInterfaceVersion < 2)
    return VK_ERROR_INITIALIZATION_FAILED;
  v->loaderLayerInterfaceVersion = 2;
  v->pfnGetInstanceProcAddr = instance_proc;
  v->pfnGetDeviceProcAddr = device_proc;
  v->pfnGetPhysicalDeviceProcAddr = NULL;
  return VK_SUCCESS;
}
