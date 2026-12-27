package donner;

import java.io.PrintStream;
import java.util.*;
import static donner.Json.object;

/** Runner state is per invocation, even when reusing a compiled program. */
final class Runner {
    private static final List<String> PARTS = List.of("part_one", "part_two");
    private final Program program;
    private final Main.Options options;
    private final Map<String,Fn> host;
    private final Map<String,Section> solutions = new HashMap<>();
    private final List<Section> tests = new ArrayList<>();
    private final List<Object> console = new ArrayList<>();
    private final PrintStream out;
    private final long start;
    private boolean started;

    Runner(Program program, Main.Options options, Read reader, PrintStream out, long start) {
        this.program = program;
        this.options = options;
        this.out = out;
        this.start = start;
        this.host = options.core ? Map.of() : Map.of(
            "read", Fn.of(1, 1, reader::read),
            "puts", Fn.of(0, Integer.MAX_VALUE, this::puts));
        for (Section s : program.sections()) {
            if (options.core || s.nested()) throw invalid(s);
            if (s.name().equals("test")) {
                if (!s.block() || s.attribute() != null && !s.attribute().equals("slow")) throw invalid(s);
                tests.add(s);
            } else declare(solutions, s);
        }
        for (Section test : tests) {
            Map<String,Section> fields = fields(test);
            if (PARTS.stream().noneMatch(fields::containsKey)) throw invalid(test);
            for (Section item : test.sections())
                if (PARTS.contains(item.name()) && !solutions.containsKey(item.name())) throw invalid(item);
        }
    }

    private static Fault invalid(Section s) { return new Fault("Section", s.pos()); }
    private static void declare(Map<String,Section> target, Section s) {
        if (s.nested() || s.attribute() != null ||
            !PARTS.contains(s.name()) && !s.name().equals("input") ||
            target.putIfAbsent(s.name(), s) != null) throw invalid(s);
        if (!s.sections().isEmpty()) throw invalid(s.sections().getFirst());
    }
    private static Map<String,Section> fields(Section test) {
        Map<String,Section> fields = new HashMap<>();
        for (Section item : test.sections()) declare(fields, item);
        return fields;
    }

    private static long elapsed(long nanos) { return (System.nanoTime() - nanos) / 1_000_000; }
    private boolean text() { return options.format.equals("text"); }
    private boolean streaming() { return options.format.equals("jsonl"); }

    private static Map<String,Object> replace(String path, Object value) {
        return object("op","replace","path",path,"value",value);
    }

    private void patch(Object... ops) {
        if (streaming()) {
            out.println(Json.encode(List.of(ops)));
            out.flush();
        }
    }

    private Object puts(Object[] args) {
        if (args.length != 0) {
            StringJoiner line = new StringJoiner(" ");
            for (Object value : args) line.add(Values.text(value));
            var event = object("message",line.toString(),"timestamp_ms",elapsed(start));
            if (text()) out.println(line);
            else if (streaming()) patch(object("op","add","path","/console/-","value",event));
            else console.add(event);
        }
        return Values.NIL;
    }

    private void begin(Map<String,Object> result) {
        if (streaming()) {
            out.println(Json.encode(result));
            patch(replace("/status","running"));
        }
        started = true;
    }

    boolean fail(Map<String,Object> error) {
        if (!started || !streaming()) return false;
        patch(replace("/status","error"), object("op","add","path","/error","value",error));
        return true;
    }

    int run() {
        boolean puzzle = PARTS.stream().anyMatch(solutions::containsKey);
        String kind = options.test ? "test" : puzzle ? "solution" : "script";
        var result = object("type",kind,"status","pending","console",console);
        int status = 0;
        if (options.test) status = runTests(result);
        else if (puzzle) solve(result);
        else {
            result.put("value", null);
            result.put("duration_ms", null);
            begin(result);
            long since = System.nanoTime();
            var value = Values.display(program.start(host).run());
            long ms = elapsed(since);
            if (text()) out.println(value);
            result.put("value",value);
            result.put("duration_ms",ms);
            patch(replace("/value",value), replace("/duration_ms",ms), replace("/status","complete"));
        }
        result.put("status","complete");
        if (!text() && !streaming()) out.println(Json.encode(result));
        return status;
    }

    private void solve(Map<String,Object> result) {
        for (String part : PARTS) if (solutions.containsKey(part))
            result.put(part, object("status","pending","value",null,"duration_ms",null));
        begin(result);
        Session base = program.start(host);
        base.run();
        if (solutions.containsKey("input")) base.bind("input", base.eval(solutions.get("input")));
        for (String part : PARTS) {
            if (!solutions.containsKey(part)) continue;
            patch(replace("/" + part + "/status","running"));
            long since = System.nanoTime();
            String value = Values.display(base.fork().eval(solutions.get(part)));
            var answer = object("status","complete","value",value,"duration_ms",elapsed(since));
            result.put(part,answer);
            if (text()) out.println(part + ": " + value);
            patch(replace("/" + part,answer));
        }
        patch(replace("/status","complete"));
    }

    private int runTests(Map<String,Object> result) {
        var records = new ArrayList<Map<String,Object>>();
        for (Section test : tests) {
            boolean slow = test.attribute() != null;
            var record = object("index",records.size()+1,"slow",slow,"status","pending");
            if (!slow || options.slow)
                for (String part : PARTS) if (fields(test).containsKey(part)) record.put(part,null);
            records.add(record);
        }
        var counts = new LinkedHashMap<String,Integer>();
        counts.put("total",tests.size());
        for (String k : List.of("passed","failed","skipped")) counts.put(k,0);
        result.put("summary",counts);
        result.put("tests",records);
        result.put("success",null);
        begin(result);
        for (int i = 0; i < tests.size(); i++) {
            Section test = tests.get(i);
            var record = records.get(i);
            String path = "/tests/" + i;
            boolean skip = test.attribute() != null && !options.slow;
            boolean succeeded = true;
            if (!skip) {
                patch(replace(path+"/status","running"));
                var fields = fields(test);
                Session base = program.start(host);
                base.run();
                Session fixture = base.fork();
                fixture.enter(test);
                boolean hasInput = fields.containsKey("input");
                Object input = hasInput ? fixture.eval(fields.get("input")) : null;
                if (hasInput) fixture.bind("input",input);
                for (String part : PARTS) {
                    if (!fields.containsKey(part)) continue;
                    Object expected = fixture.fork().eval(fields.get(part));
                    Session solution = fixture.fork(base);
                    if (hasInput) solution.bind("input",input);
                    Object actual = solution.eval(solutions.get(part));
                    boolean passed = expected.equals(actual);
                    succeeded &= passed;
                    record.put(part,object("expected",Values.display(expected),
                        "actual",Values.display(actual),"passed",passed));
                }
            }
            record.put("status",skip ? "skipped" : "complete");
            String count = skip ? "skipped" : succeeded ? "passed" : "failed";
            int updated = counts.merge(count,1,Integer::sum);
            patch(replace(path,record),replace("/summary/"+count,updated));
            if (text()) out.println("Test " + (i+1) + " " + (skip ? "skip" : succeeded ? "pass" : "fail"));
        }
        boolean success = counts.get("failed") == 0;
        result.put("success",success);
        if (text()) out.printf("Total %d, passed %d, failed %d, skipped %d%n",
            tests.size(),counts.get("passed"),counts.get("failed"),counts.get("skipped"));
        patch(replace("/success",success),replace("/status","complete"));
        return success ? 0 : 3;
    }
}
