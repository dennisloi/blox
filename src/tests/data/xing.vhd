library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity xing is
  port (
    clk_a   : in    std_logic;
    clk_b   : in    std_logic;
    lvl_i   : in    std_logic;
    go_i    : in    std_logic;
    lvl_o   : out   std_logic;
    gone_o  : out   natural;
    pair_o  : out   std_logic_vector(15 downto 0);
    count_o : out   unsigned(3 downto 0)
  );
end entity xing;

architecture rtl of xing is
  signal lvl_s   : std_logic := '0';
  signal go_s    : std_logic := '0';
  signal bus_s   : std_logic_vector(15 downto 0) := x"00FF";
  signal cnt_s   : unsigned(3 downto 0) := (others => '0');
  signal lvl_b_s : std_logic := '0';
  signal gone_s  : natural := 0;
  signal bus_b_s : std_logic_vector(15 downto 0) := x"00FF";
  signal cnt_b_s : unsigned(3 downto 0) := (others => '0');
begin
  -- a value and its complement: they only fit when they arrive together
  p_a : process (clk_a) is
  begin
    if rising_edge(clk_a) then
      lvl_s <= lvl_i;
      go_s <= go_i;
      cnt_s <= cnt_s + 1;
      bus_s <= std_logic_vector(unsigned(bus_s(15 downto 8)) + 1) & std_logic_vector(unsigned(bus_s(7 downto 0)) - 1);
    end if;
  end process p_a;

  p_b : process (clk_b) is
  begin
    if rising_edge(clk_b) then
      lvl_b_s <= not (not lvl_s);
      if go_s = '1' then
        gone_s <= gone_s + 1;
      end if;
      bus_b_s <= bus_s;
      cnt_b_s <= cnt_s;
    end if;
  end process p_b;

  lvl_o <= lvl_b_s;
  gone_o <= gone_s;
  pair_o <= bus_b_s;
  count_o <= cnt_b_s;
end architecture rtl;
