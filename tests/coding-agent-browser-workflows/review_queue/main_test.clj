(ns review-queue.main-test
  (:require [cheshire.core :as json]
            [clojure.string :as str]
            [clojure.test :refer [deftest is testing]]
            [review-queue.group :as group]
            [review-queue.main :as main]))

(def ^:private pr "https://github.com/o/r/pull/1")
(def ^:private pr2 "https://github.com/o/r/pull/2")
(def ^:private report "https://github.com/o/r/issues/3")

(def ^:private header "GroupID\tTitle\tSubtitle\tMessage\tDelivered At")

(def ^:private set-ok
  {:exit 0
   :out (json/generate-string {:protocol 1 :ok true :command "set"
                               :group {:title "Review" :windowId 7 :created false}
                               :opened 2 :closed 1 :kept [] :unchecked 0 :loading 0})})

(defn- failed [code message]
  (json/generate-string {:protocol 1 :ok false :error {:code code :message message}}))

(def ^:private no-group {:exit 1 :out (failed "no-group" "no tab group is titled \"Review\"")})

(defn- holding
  "What `get --json` answers for a group holding `urls`."
  [urls]
  {:exit 0
   :out (json/generate-string {:protocol 1 :ok true :command "get"
                               :group {:title "Review" :windowId 7}
                               :tabs (mapv (fn [url] {:url url :title "t"}) urls)})})

(defn- recorded
  "Stubs of afplay, terminal-notifier, osascript and declarative-tab-groups:
  `found` names the commands on the path, `listed` is what
  `terminal-notifier -list` prints, and `answers` is what each
  declarative-tab-groups subcommand exits with and prints, by default no
  group to `get` and success to `set`. Every call lands in the returned
  atom, tagged by how it ran."
  ([found listed] (recorded found listed {}))
  ([found listed answers]
   (let [calls (atom [])
         answers (merge {"get" no-group "set" set-ok} answers)]
     [calls {:run (fn [cmd] (swap! calls conj [:run cmd])
                    (cond
                      (= "declarative-tab-groups" (first cmd)) (answers (second cmd))
                      (= "-list" (second cmd)) {:exit 0 :out listed}
                      :else {:exit 0 :out ""}))
             :spawn (fn [cmd] (swap! calls conj [:spawn cmd]))
             :which #(contains? found %)
             :sleep (fn [ms] (swap! calls conj [:sleep ms]))}])))

(def ^:private note {:title "Review ready" :message "1 to review: say \"hi\"" :url pr :group "review"})

(deftest notify
  (testing "the sound starts without waiting, terminal-notifier shows the notification, and -list checks it"
    (let [[calls env] (recorded #{"terminal-notifier"} (str header "\nreview\tReview ready\t\tx\t2026"))]
      (is (= {:delivered true} (main/notify! note "/x/Handoff.caf" env)))
      (is (= [[:spawn ["afplay" "/x/Handoff.caf"]]
              [:run ["terminal-notifier" "-title" "Review ready" "-message" "1 to review: say \"hi\""
                     "-group" "review" "-open" pr]]
              [:run ["terminal-notifier" "-list" "review"]]]
             @calls))))
  (testing "a notification -list doesn't show isn't delivered"
    (let [[_ env] (recorded #{"terminal-notifier"} header)]
      (is (= {:delivered false} (main/notify! note "/x/Handoff.caf" env)))))
  (testing "without terminal-notifier, osascript shows it, quoted, unchecked"
    (let [[calls env] (recorded #{} "")]
      (is (= {} (main/notify! note "/x/Handoff.caf" env)))
      (is (= [:run ["osascript" "-e"
                    "display notification \"1 to review: say \\\"hi\\\"\" with title \"Review ready\""]]
             (second @calls))))))

(deftest announce
  (testing "what will load shows with the sound in its own group, then it waits 1 second"
    (let [[calls env] (recorded #{"terminal-notifier"} (str header "\nreview-start\tReview queue\t\tx\t2026"))
          steps (group/announcement "Review" [pr pr2 report])]
      (is (= {:delivered true} (main/announce! steps "/x/Handoff.caf" env)))
      (is (= [[:spawn ["afplay" "/x/Handoff.caf"]]
              [:run ["terminal-notifier" "-title" "Review queue" "-message" (:message steps)
                     "-group" "review-start"]]
              [:run ["terminal-notifier" "-list" "review-start"]]
              [:sleep 1000]]
             @calls)))))

(deftest sounds
  (testing "the notice before a reconcile plays Slide, and Review ready plays Handoff, each its own option"
    (is (= {:announce-sound "/System/Library/PrivateFrameworks/ToneLibrary.framework/Versions/A/Resources/AlertTones/EncoreInfinitum/Slide-EncoreInfinitum.caf"
            :sound "/System/Library/PrivateFrameworks/ToneLibrary.framework/Versions/A/Resources/AlertTones/EncoreInfinitum/Handoff-EncoreInfinitum.caf"}
           (select-keys (main/options []) [:announce-sound :sound])))
    (is (= "/x/Other.caf" (:announce-sound (main/options ["--announce-sound" "/x/Other.caf"]))))))

(defn- item [url kind] {:url url :kind kind :topic "t"})

(defn- programs
  "Each call's tag and program, or a sleep's milliseconds."
  [calls]
  (mapv (fn [[how x]] [how (if (vector? x) (first x) x)]) calls))

(def ^:private get-review ["declarative-tab-groups" "get" "--group" "Review" "--json"])

(def ^:private readme "https://github.com/nhooey/chrome-extension-declarative-tab-groups")

(deftest set-group
  (testing "the group is read, then set once, in a window of its own if need be, the URLs on their Overview after --"
    (let [[calls env] (recorded #{"declarative-tab-groups"} "")]
      (main/reconcile! (main/options []) [(item pr :merge) (item (str pr2 "/files") :merge)
                                          (item report :report)] env)
      (is (= [[:run get-review]
              [:run ["declarative-tab-groups" "set" "--group" "Review" "--create-window" "--json" "--"
                     pr pr2 report]]]
             @calls))))
  (testing "a group already holding exactly the queue's URLs is left alone, silently"
    (let [[calls env] (recorded #{"declarative-tab-groups" "terminal-notifier"} ""
                                {"get" (holding [pr pr2])})
          result (main/reconcile! (main/options ["--announce" "--notify"])
                                  [(item pr :merge) (item pr2 :merge)] env)]
      (is (= {:unchanged true} result))
      (is (= [[:run get-review]] @calls))))
  (testing "an empty queue with no group does nothing"
    (let [[calls env] (recorded #{"declarative-tab-groups" "terminal-notifier"} "")
          result (main/reconcile! (main/options ["--announce" "--notify"]) [] env)]
      (is (= {:unchanged true} result))
      (is (= [[:run get-review]] @calls))))
  (testing "an empty queue with a group holding pages sets it with no URL, silently, since nothing is ready"
    (let [[calls env] (recorded #{"declarative-tab-groups" "terminal-notifier"} "" {"get" (holding [pr])})
          result (main/reconcile! (main/options ["--announce" "--notify"]) [] env)]
      (is (= [[:run get-review]
              [:run ["declarative-tab-groups" "set" "--group" "Review" "--create-window" "--json" "--"]]]
             @calls))
      (is (nil? (:announcement result)))
      (is (nil? (:notification result)))))
  (testing "the preferences' title names the group"
    (let [[calls env] (recorded #{"declarative-tab-groups"} "")]
      (main/reconcile! (main/options ["--group" "Mine to review"]) [(item pr :merge)] env)
      (is (= [[:run ["declarative-tab-groups" "get" "--group" "Mine to review" "--json"]]
              [:run ["declarative-tab-groups" "set" "--group" "Mine to review" "--create-window" "--json" "--" pr]]]
             @calls))))
  (testing "a group holding other pages: --announce tells the user before it is set, and --notify after"
    (let [[calls env] (recorded #{"declarative-tab-groups" "terminal-notifier"} "" {"get" (holding [pr2])})
          result (main/reconcile! (main/options ["--announce" "--notify"]) [(item pr :merge)] env)]
      (is (= [[:run "declarative-tab-groups"]
              [:spawn "afplay"] [:run "terminal-notifier"] [:run "terminal-notifier"] [:sleep 1000]
              [:run "declarative-tab-groups"]
              [:spawn "afplay"] [:run "terminal-notifier"] [:run "terminal-notifier"]]
             (programs @calls)))
      (is (= "Review queue" (get-in result [:announcement :title])))
      (is (= "Review ready" (get-in result [:notification :title])))))
  (testing "a failed set tells no one the group is ready"
    (let [[calls env] (recorded #{"declarative-tab-groups" "terminal-notifier"} ""
                                {"set" {:exit 4 :out "" :err ""}})
          result (main/reconcile! (main/options ["--notify"]) [(item pr :merge)] env)]
      (is (contains? result :failure))
      (is (nil? (:notification result)))
      (is (= [[:run "declarative-tab-groups"] [:run "declarative-tab-groups"]] (programs @calls)))))
  (testing "a get that can't reach Chrome fails as set does, naming the install step, and sets nothing"
    (let [[calls env] (recorded #{"declarative-tab-groups"} ""
                                {"get" {:exit 4 :out (failed "not-connected" "no host listens")}})
          {:keys [failure] :as result} (main/reconcile! (main/options []) [(item pr :merge)] env)]
      (is (= [:failure] (keys result)))
      (is (str/includes? failure "not-connected: no host listens"))
      (is (str/includes? failure readme))
      (is (= [[:run get-review]] @calls))))
  (testing "any other get failure is reported with its code and message, and sets nothing"
    (let [[calls env] (recorded #{"declarative-tab-groups"} ""
                                {"get" {:exit 1 :out (failed "ambiguous-group" "2 tab groups are titled \"Review\"")}})]
      (is (= {:failure "declarative-tab-groups failed: ambiguous-group: 2 tab groups are titled \"Review\""}
             (main/reconcile! (main/options []) [(item pr :merge)] env)))
      (is (= [[:run get-review]] @calls)))))

(deftest responses
  (testing "exit 0: the group, as the command reports it"
    (is (= {:tab-group {:group {:title "Review" :windowId 7 :created false}
                        :opened 2 :closed 1 :kept [] :unchecked 0 :loading 0}}
           (main/response set-ok))))
  (testing "exit 3 is no failure: the kept tabs, by URL and title, stay open for their forms"
    (let [kept [{:url "https://github.com/o/r/issues/new" :title "New issue"}]
          result (main/response {:exit 3 :out (json/generate-string
                                               (assoc (json/parse-string (:out set-ok) true) :kept kept))})]
      (is (nil? (:failure result)))
      (is (= kept (get-in result [:tab-group :kept])))))
  (testing "exit 4: not connected, naming the install step"
    (let [{:keys [failure tab-group]} (main/response {:exit 4 :out (failed "not-connected" "no host listens")})]
      (is (nil? tab-group))
      (is (str/includes? failure "not-connected: no host listens"))
      (is (str/includes? failure readme))))
  (testing "exit 1: the response's error code and message"
    (is (= {:failure "declarative-tab-groups failed: no-window: no Chrome window can hold the group"
            :code "no-window"}
           (main/response {:exit 1 :out (failed "no-window" "no Chrome window can hold the group")
                           :err "declarative-tab-groups: no-window: no Chrome window can hold the group\n"}))))
  (testing "exit 2: the usage error the command printed"
    (is (= {:failure "declarative-tab-groups refused its arguments: declarative-tab-groups: unknown option --x"}
           (main/response {:exit 2 :out "" :err "declarative-tab-groups: unknown option --x\n"}))))
  (testing "output that isn't JSON is a failure"
    (is (= {:failure "declarative-tab-groups exited 0 without a JSON response: opened 2"}
           (main/response {:exit 0 :out "opened 2\n"}))))
  (testing "a crash with nothing on standard output names what it said on standard error"
    (is (= {:failure "declarative-tab-groups exited 1 without a JSON response: TypeError: boom"}
           (main/response {:exit 1 :out "" :err "TypeError: boom\n"}))))
  (testing "the command missing from the PATH: nothing runs, and the install step is named"
    (let [[calls env] (recorded #{"terminal-notifier"} "")
          {:keys [failure]} (main/reconcile! (main/options ["--announce" "--notify"]) [(item pr :merge)] env)]
      (is (str/includes? failure "declarative-tab-groups isn't on the PATH"))
      (is (str/includes? failure readme))
      (is (str/includes? failure "declarative-tab-groups install"))
      (is (= [] @calls)))))

(deftest reports
  (testing "a set group is a success, with nothing to say"
    (is (= {:warnings [] :exit 0} (main/report (main/response set-ok)))))
  (testing "kept tabs, by title and URL, and tabs closed unchecked are said, as a success"
    (is (= {:warnings ["left open for its unsubmitted form: New issue https://github.com/o/r/issues/new"
                       "2 tabs were closed without the unsubmitted-form check"]
            :exit 0}
           (main/report {:tab-group {:kept [{:url "https://github.com/o/r/issues/new" :title "New issue"}]
                                     :unchecked 2}}))))
  (testing "one tab closed unchecked"
    (is (= ["1 tab was closed without the unsubmitted-form check"]
           (:warnings (main/report {:tab-group {:kept [] :unchecked 1}})))))
  (testing "an undelivered notification is said"
    (is (= ["the Review ready notification wasn't delivered"]
           (:warnings (main/report {:tab-group {:kept [] :unchecked 0}
                                    :notification {:delivered false}})))))
  (testing "a failure is said, and the program exits 1"
    (is (= {:warnings ["declarative-tab-groups failed: busy: try again"] :exit 1}
           (main/report {:failure "declarative-tab-groups failed: busy: try again"})))))

(deftest unknown-options
  (testing "every option the program doesn't define is a usage error, before anything runs"
    (doseq [args [["--app" "Google Chrome"] ["--launch"] ["--open-window"] ["--tabs" "[]"]
                  ["--focus-window" "42"]]]
      (let [{:keys [usage opts]} (main/parse-args args)]
        (is (nil? opts) (str args))
        (is (str/includes? (str usage) (str "Unknown option: " (first args))) (str args))
        (is (str/includes? (str usage) "Usage: review-queue") (str args)))))
  (testing "the options it defines, and a queue file, parse"
    (is (= {:group "Mine" :announce true}
           (select-keys (:opts (main/parse-args ["--group" "Mine" "--announce" "q.edn"])) [:group :announce])))
    (is (= ["q.edn"] (:args (main/parse-args ["--group" "Mine" "q.edn"]))))))
