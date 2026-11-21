#include "shim.h"

#include <cstdlib>
#include <cstring>
#include <future>
#include <memory>
#include <string>
#include <vector>

#include "translator/parser.h"
#include "translator/response.h"
#include "translator/response_options.h"
#include "translator/service.h"

using namespace marian::bergamot;

#define EXPORT __attribute__((visibility("default")))

struct bt_engine {
  std::unique_ptr<AsyncService> service;
  std::shared_ptr<TranslationModel> model;
};

static char *dup(const std::string &s) {
  char *p = static_cast<char *>(std::malloc(s.size() + 1));
  std::memcpy(p, s.data(), s.size());
  p[s.size()] = 0;
  return p;
}

extern "C" EXPORT bt_engine *bt_new(const char *config_yaml, int workers, char **err) {
  try {
    AsyncService::Config cfg;
    cfg.numWorkers = workers < 1 ? 1 : static_cast<size_t>(workers);
    cfg.cacheSize = 0;
    cfg.logger.level = "off";
    auto e = std::make_unique<bt_engine>();
    e->service = std::make_unique<AsyncService>(cfg);
    auto options = parseOptionsFromString(config_yaml, /*validate=*/false);
    e->model = e->service->createCompatibleModel(options);
    return e.release();
  } catch (const std::exception &ex) {
    if (err) *err = dup(ex.what());
  } catch (...) {
    if (err) *err = dup("erro desconhecido em bt_new");
  }
  return nullptr;
}

extern "C" EXPORT int bt_translate(bt_engine *e, const char *const *in, size_t n, char **out, char **err) {
  try {
    std::vector<std::future<Response>> futs;
    futs.reserve(n);
    std::vector<std::shared_ptr<std::promise<Response>>> proms;
    proms.reserve(n);
    ResponseOptions opts;
    for (size_t i = 0; i < n; ++i) {
      auto p = std::make_shared<std::promise<Response>>();
      futs.push_back(p->get_future());
      proms.push_back(p);
      e->service->translate(e->model, std::string(in[i]),
                            [p](Response &&r) { p->set_value(std::move(r)); }, opts);
    }
    for (size_t i = 0; i < n; ++i) out[i] = dup(futs[i].get().target.text);
    return 0;
  } catch (const std::exception &ex) {
    if (err) *err = dup(ex.what());
  } catch (...) {
    if (err) *err = dup("erro desconhecido em bt_translate");
  }
  return 1;
}

extern "C" EXPORT void bt_free_string(char *s) { std::free(s); }
extern "C" EXPORT void bt_free(bt_engine *e) { delete e; }
