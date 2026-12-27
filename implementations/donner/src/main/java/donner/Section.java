package donner;

import java.util.List;

/** A deferred suite. A nested section inside an ordinary expression is marked separately. */
public record Section(String name, String attribute, int pos, boolean block,
                      List<Section> sections, int id, boolean nested) {}
